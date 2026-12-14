//! Maven `pom.xml` build-model parsing (roadmap item 2.4).
//!
//! Parses the documented subset of a Maven POM into a [`MavenModel`]:
//! project coordinates (`groupId`/`artifactId`/`version`/`packaging`,
//! with `<parent>` recorded but not resolved), `<modules>` resolved
//! against the filesystem, `<dependencies>` and
//! `<dependencyManagement>` entries (scope, optional, classifier,
//! type, exclusions), `<properties>`, `<profiles>` (id + their
//! dependencies/properties), `<build><plugins>`, and `<repositories>`.
//!
//! # Documented subset and approximations
//!
//! - XML is parsed with `quick-xml` into a minimal element tree;
//!   namespace prefixes are stripped to local names, so both
//!   default-namespace and prefixed POMs work. Comments, CDATA, and
//!   processing instructions are ignored; malformed XML errors.
//! - `${...}` property interpolation is applied to modeled scalar
//!   fields using `<properties>` entries plus the self coordinates
//!   (`${project.*}`/`${pom.*}`) and `${parent.*}` fallbacks. Parent
//!   POMs are **not** resolved — `${parent.version}` etc. stay
//!   unresolved and are recorded verbatim. `${settings.*}`, CI
//!   properties, and `.mvn/maven.config` `-D` properties are not
//!   modeled.
//! - `<dependencyManagement>` entries are recorded separately; they
//!   constrain versions but are not merged into `<dependencies>`.
//! - `<scope>` defaults to `compile`; `<optional>` defaults to false;
//!   `<type>` defaults to `jar`. `<exclusions>` record
//!   `groupId:artifactId` pairs.
//! - `<profiles>` are recorded with their `id`, dependencies,
//!   dependency-management entries, and properties; profile
//!   `<activation>` conditions are not evaluated and profile modules
//!   are ignored.
//! - `<build>` records plugin coordinates and nothing else: goals,
//!   executions, pluginManagement, extensions, and `<resources>`/
//!   `<testResources>` directory overrides are not modeled.
//! - `<modules>` entries resolve to directories containing a
//!   `pom.xml`, like Cargo workspace member resolution; unmatched
//!   entries are reported, not errors.
//! - BOM imports (`<type>pom</type><scope>import</scope>`) are
//!   recorded as ordinary dependencies; they are not expanded.

use quick_xml::events::Event;
use quick_xml::Reader;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A `<parent>` reference. Coordinates are recorded verbatim; the
/// parent POM is not loaded or resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MavenParent {
    pub group_id: Option<String>,
    pub artifact_id: Option<String>,
    pub version: Option<String>,
    /// `relativePath`, verbatim (`../pom.xml` by Maven default when
    /// absent — recorded as `None`).
    pub relative_path: Option<String>,
}

/// Which dependency section a [`MavenDependency`] came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum DepSection {
    /// `<dependencies>`
    Dependencies,
    /// `<dependencyManagement><dependencies>`
    DependencyManagement,
    /// Inside a `<profile>`'s `<dependencies>`.
    ProfileDependencies,
    /// Inside a `<profile>`'s `<dependencyManagement>`.
    ProfileDependencyManagement,
}

impl DepSection {
    pub fn name(self) -> &'static str {
        match self {
            DepSection::Dependencies => "dependencies",
            DepSection::DependencyManagement => "dependencyManagement",
            DepSection::ProfileDependencies => "profile dependencies",
            DepSection::ProfileDependencyManagement => "profile dependencyManagement",
        }
    }
}

/// A single `<dependency>` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MavenDependency {
    pub group_id: String,
    pub artifact_id: String,
    /// Raw version text after `${...}` interpolation; `None` when the
    /// POM omits it (version may come from dependencyManagement or a
    /// parent — not resolved).
    pub version: Option<String>,
    /// `<scope>` verbatim, defaulting to `compile`.
    pub scope: String,
    /// `<optional>true</optional>`.
    pub optional: bool,
    /// `<type>`, defaulting to `jar`.
    pub dep_type: String,
    /// `<classifier>`, when present.
    pub classifier: Option<String>,
    /// `<exclusions>` as `groupId:artifactId` pairs.
    pub exclusions: Vec<String>,
    /// The `<dependency>` element's raw text range is not recorded;
    /// `section` identifies which table produced it.
    pub section: DepSection,
}

/// A `<profile>`: id plus the modeled contents.
#[derive(Debug, Clone, Default, Serialize)]
pub struct MavenProfile {
    pub id: String,
    /// Activation hint text (`<activation>` children kinds), for
    /// display only — conditions are not evaluated.
    pub activation: Vec<String>,
    pub dependencies: Vec<MavenDependency>,
    pub dependency_management: Vec<MavenDependency>,
    pub properties: BTreeMap<String, String>,
}

/// A `<build><plugins><plugin>` coordinate triple.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MavenPlugin {
    pub group_id: String,
    pub artifact_id: String,
    pub version: Option<String>,
}

/// A `<repository>` or `<pluginRepository>` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MavenRepository {
    pub id: Option<String>,
    pub url: Option<String>,
    /// `releases`/`snapshots` `<enabled>` flags, when present.
    pub releases_enabled: Option<bool>,
    pub snapshots_enabled: Option<bool>,
}

/// Parsed Maven POM.
#[derive(Debug, Clone, Default, Serialize)]
pub struct MavenModel {
    /// The `pom.xml` file that was parsed.
    pub manifest: PathBuf,
    /// Effective project coordinates after `${...}` interpolation.
    /// `group_id`/`version` fall back to `<parent>` when the project
    /// omits them (Maven's inheritance rule, one level only).
    pub group_id: Option<String>,
    pub artifact_id: Option<String>,
    pub version: Option<String>,
    /// `<packaging>`, defaulting to `jar`.
    pub packaging: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub parent: Option<MavenParent>,
    /// `<modules><module>` entries, verbatim.
    pub modules: Vec<String>,
    /// Module entries resolved to directories containing a `pom.xml`,
    /// manifest-dir-relative and sorted/deduped.
    pub module_dirs: Vec<PathBuf>,
    /// Module entries that resolved to no POM directory.
    pub unmatched_modules: Vec<String>,
    /// `<dependencies>` and `<dependencyManagement>` entries
    /// (`section` distinguishes them); profile-scoped dependencies
    /// live on [`MavenProfile`] instead.
    pub dependencies: Vec<MavenDependency>,
    /// `<properties>` entries, verbatim (values may themselves
    /// contain `${...}` references — not recursively expanded).
    pub properties: BTreeMap<String, String>,
    pub profiles: Vec<MavenProfile>,
    /// `<build><plugins>` coordinates (pluginManagement excluded).
    pub build_plugins: Vec<MavenPlugin>,
    /// `<repositories>` entries.
    pub repositories: Vec<MavenRepository>,
    /// `<pluginRepositories>` entries.
    pub plugin_repositories: Vec<MavenRepository>,
}

impl MavenModel {
    /// Dependencies in the plain `<dependencies>` section.
    pub fn dependencies_of(&self) -> impl Iterator<Item = &MavenDependency> {
        self.dependencies
            .iter()
            .filter(|d| d.section == DepSection::Dependencies)
    }
}

/// Parse a `pom.xml` file into a [`MavenModel`]. `path` may point at
/// the POM file itself.
pub fn parse_maven_pom(path: &Path) -> io::Result<MavenModel> {
    let text = fs::read_to_string(path)?;
    let root = parse_xml(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let manifest_dir = path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    Ok(build_model(path, &manifest_dir, &root))
}

// ---------------------------------------------------------------------------
// Minimal XML DOM
// ---------------------------------------------------------------------------

/// A parsed XML element: local name (namespace prefix stripped),
/// direct text content, attributes, and children.
#[derive(Debug, Default)]
struct XmlNode {
    name: String,
    text: String,
    children: Vec<XmlNode>,
}

impl XmlNode {
    fn child(&self, name: &str) -> Option<&XmlNode> {
        self.children.iter().find(|c| c.name == name)
    }

    fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a XmlNode> {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// Direct text content with surrounding whitespace trimmed.
    fn text_trimmed(&self) -> String {
        self.text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Parse XML text into a single root [`XmlNode`]. Tolerates comments,
/// CDATA, processing instructions, doctypes, and namespace prefixes
/// (stripped to local names). Text from mixed content is concatenated.
/// Maximum XML element nesting accepted (roadmap 4.4 input hardening):
/// hostile `pom.xml` files with pathologically deep nesting must error
/// rather than build a tree deep enough to overflow the stack on drop.
const MAX_XML_DEPTH: usize = 256;

fn parse_xml(text: &str) -> Result<XmlNode, String> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(true);
    // Build a stack of open elements; the root is the first Start.
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut roots: Vec<XmlNode> = Vec::new();
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                if stack.len() >= MAX_XML_DEPTH {
                    return Err("XML nesting depth limit exceeded".to_string());
                }
                let name = local_name(e.name().as_ref()).to_string();
                stack.push(XmlNode {
                    name,
                    ..Default::default()
                });
            }
            Ok(Event::Empty(e)) => {
                let name = local_name(e.name().as_ref()).to_string();
                attach(
                    &mut stack,
                    &mut roots,
                    XmlNode {
                        name,
                        ..Default::default()
                    },
                );
            }
            Ok(Event::Text(e)) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&e);
                }
            }
            Ok(Event::CData(e)) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(e.as_ref());
                }
            }
            Ok(Event::End(_)) => {
                if let Some(node) = stack.pop() {
                    attach(&mut stack, &mut roots, node);
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("XML parse error: {e}")),
        }
        buf.clear();
    }
    if stack.len() > 1 || roots.len() > 1 {
        return Err("XML document has multiple or unclosed roots".to_string());
    }
    roots
        .pop()
        .ok_or_else(|| "XML document has no root element".to_string())
}

/// Attach a completed element to its parent (or the root list).
fn attach(stack: &mut [XmlNode], roots: &mut Vec<XmlNode>, node: XmlNode) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else {
        roots.push(node);
    }
}

/// Strip a `prefix:` namespace qualifier, returning the local name.
fn local_name(name: &str) -> &str {
    name.rsplit_once(':')
        .map(|(_, local)| local)
        .unwrap_or(name)
}

// ---------------------------------------------------------------------------
// Model construction
// ---------------------------------------------------------------------------

fn build_model(path: &Path, manifest_dir: &Path, root: &XmlNode) -> MavenModel {
    // Maven POMs wrap everything in <project>; tolerate a bare
    // <project> or a document whose root is already <project>.
    let project = if root.name == "project" {
        root
    } else {
        root.child("project").unwrap_or(root)
    };

    let mut model = MavenModel {
        manifest: path.to_path_buf(),
        packaging: "jar".to_string(),
        ..Default::default()
    };

    // <parent>
    if let Some(p) = project.child("parent") {
        model.parent = Some(MavenParent {
            group_id: text_of(p, "groupId"),
            artifact_id: text_of(p, "artifactId"),
            version: text_of(p, "version"),
            relative_path: text_of(p, "relativePath"),
        });
    }

    // <properties> first so interpolation can use them.
    if let Some(props) = project.child("properties") {
        for c in &props.children {
            let v = c.text_trimmed();
            if !v.is_empty() {
                model.properties.insert(c.name.clone(), v);
            }
        }
    }

    // Scalar coordinates (interpolation applied after collection).
    let mut group_id = text_of(project, "groupId");
    let mut version = text_of(project, "version");
    model.artifact_id = text_of(project, "artifactId");
    if let Some(p) = text_of(project, "packaging") {
        model.packaging = p;
    }
    model.name = text_of(project, "name");
    model.description = text_of(project, "description");

    // Maven inheritance: project groupId/version default to parent's.
    if let Some(parent) = &model.parent {
        if group_id.is_none() {
            group_id = parent.group_id.clone();
        }
        if version.is_none() {
            version = parent.version.clone();
        }
    }

    // Interpolation context: project coords + parent + properties.
    let group_id = group_id
        .take()
        .map(|g| interpolate(&g, &model.properties, None, version.as_deref()));
    let version = version
        .take()
        .map(|v| interpolate(&v, &model.properties, group_id.as_deref(), None));
    model.group_id = group_id;
    model.version = version;
    model.artifact_id = model.artifact_id.take().map(|a| {
        interpolate(
            &a,
            &model.properties,
            model.group_id.as_deref(),
            model.version.as_deref(),
        )
    });
    model.name = model.name.take().map(|n| {
        interpolate(
            &n,
            &model.properties,
            model.group_id.as_deref(),
            model.version.as_deref(),
        )
    });
    model.description = model.description.take().map(|d| {
        interpolate(
            &d,
            &model.properties,
            model.group_id.as_deref(),
            model.version.as_deref(),
        )
    });

    // <modules>
    if let Some(modules) = project.child("modules") {
        for m in modules.children_named("module") {
            let entry = m.text_trimmed();
            if !entry.is_empty() {
                model.modules.push(entry);
            }
        }
    }
    for entry in &model.modules {
        let dir = manifest_dir.join(entry);
        if dir.join("pom.xml").is_file() {
            model
                .module_dirs
                .push(dir.strip_prefix(manifest_dir).unwrap_or(&dir).to_path_buf());
        } else {
            model.unmatched_modules.push(entry.clone());
        }
    }
    model.module_dirs.sort();
    model.module_dirs.dedup();

    // <dependencies> and <dependencyManagement>
    if let Some(deps) = project.child("dependencies") {
        for d in deps.children_named("dependency") {
            model.dependencies.push(parse_dependency(
                d,
                DepSection::Dependencies,
                &model.properties,
                model.group_id.as_deref(),
                model.version.as_deref(),
            ));
        }
    }
    if let Some(dm) = project.child("dependencyManagement") {
        if let Some(deps) = dm.child("dependencies") {
            for d in deps.children_named("dependency") {
                model.dependencies.push(parse_dependency(
                    d,
                    DepSection::DependencyManagement,
                    &model.properties,
                    model.group_id.as_deref(),
                    model.version.as_deref(),
                ));
            }
        }
    }

    // <profiles>
    if let Some(profiles) = project.child("profiles") {
        for p in profiles.children_named("profile") {
            let mut profile = MavenProfile {
                id: text_of(p, "id").unwrap_or_default(),
                ..Default::default()
            };
            if let Some(act) = p.child("activation") {
                // Record the activation child element names as a hint;
                // conditions are not evaluated.
                for c in &act.children {
                    profile.activation.push(c.name.clone());
                }
            }
            if let Some(props) = p.child("properties") {
                for c in &props.children {
                    let v = c.text_trimmed();
                    if !v.is_empty() {
                        profile.properties.insert(c.name.clone(), v);
                    }
                }
            }
            if let Some(deps) = p.child("dependencies") {
                for d in deps.children_named("dependency") {
                    profile.dependencies.push(parse_dependency(
                        d,
                        DepSection::ProfileDependencies,
                        &model.properties,
                        model.group_id.as_deref(),
                        model.version.as_deref(),
                    ));
                }
            }
            if let Some(dm) = p.child("dependencyManagement") {
                if let Some(deps) = dm.child("dependencies") {
                    for d in deps.children_named("dependency") {
                        profile.dependency_management.push(parse_dependency(
                            d,
                            DepSection::ProfileDependencyManagement,
                            &model.properties,
                            model.group_id.as_deref(),
                            model.version.as_deref(),
                        ));
                    }
                }
            }
            if !profile.id.is_empty() {
                model.profiles.push(profile);
            }
        }
    }

    // <build><plugins>
    if let Some(build) = project.child("build") {
        if let Some(plugins) = build.child("plugins") {
            for pl in plugins.children_named("plugin") {
                if let Some(dep) = parse_plugin(
                    pl,
                    &model.properties,
                    model.group_id.as_deref(),
                    model.version.as_deref(),
                ) {
                    model.build_plugins.push(dep);
                }
            }
        }
    }

    // <repositories> / <pluginRepositories>
    if let Some(repos) = project.child("repositories") {
        for r in repos.children_named("repository") {
            model.repositories.push(parse_repository(r));
        }
    }
    if let Some(repos) = project.child("pluginRepositories") {
        for r in repos.children_named("pluginRepository") {
            model.plugin_repositories.push(parse_repository(r));
        }
    }

    model
}

/// Direct-child text of `parent`'s `name` element.
fn text_of(parent: &XmlNode, name: &str) -> Option<String> {
    let t = parent.child(name)?.text_trimmed();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

/// Parse one `<dependency>` element.
fn parse_dependency(
    node: &XmlNode,
    section: DepSection,
    properties: &BTreeMap<String, String>,
    project_group: Option<&str>,
    project_version: Option<&str>,
) -> MavenDependency {
    let interp = |raw: Option<String>| -> Option<String> {
        raw.map(|r| interpolate(&r, properties, project_group, project_version))
    };
    let mut exclusions = Vec::new();
    if let Some(ex) = node.child("exclusions") {
        for e in ex.children_named("exclusion") {
            let g = text_of(e, "groupId").unwrap_or_default();
            let a = text_of(e, "artifactId").unwrap_or_default();
            if !g.is_empty() && !a.is_empty() {
                exclusions.push(format!("{g}:{a}"));
            }
        }
    }
    MavenDependency {
        group_id: interp(text_of(node, "groupId")).unwrap_or_default(),
        artifact_id: interp(text_of(node, "artifactId")).unwrap_or_default(),
        version: interp(text_of(node, "version")),
        scope: interp(text_of(node, "scope")).unwrap_or_else(|| "compile".to_string()),
        optional: text_of(node, "optional").is_some_and(|v| v == "true"),
        dep_type: interp(text_of(node, "type")).unwrap_or_else(|| "jar".to_string()),
        classifier: interp(text_of(node, "classifier")),
        exclusions,
        section,
    }
}

/// Parse one `<plugin>` element into a [`MavenPlugin`].
fn parse_plugin(
    node: &XmlNode,
    properties: &BTreeMap<String, String>,
    project_group: Option<&str>,
    project_version: Option<&str>,
) -> Option<MavenPlugin> {
    let interp = |raw: Option<String>| -> Option<String> {
        raw.map(|r| interpolate(&r, properties, project_group, project_version))
    };
    let group_id =
        interp(text_of(node, "groupId")).unwrap_or_else(|| "org.apache.maven.plugins".to_string());
    let artifact_id = interp(text_of(node, "artifactId"))?;
    Some(MavenPlugin {
        group_id,
        artifact_id,
        version: interp(text_of(node, "version")),
    })
}

/// Parse one `<repository>`/`<pluginRepository>` element.
fn parse_repository(node: &XmlNode) -> MavenRepository {
    let enabled = |name: &str| -> Option<bool> {
        node.child(name)
            .and_then(|n| n.child("enabled"))
            .map(|e| e.text_trimmed() == "true")
    };
    MavenRepository {
        id: node
            .child("id")
            .map(|c| c.text_trimmed())
            .filter(|s| !s.is_empty()),
        url: node
            .child("url")
            .map(|c| c.text_trimmed())
            .filter(|s| !s.is_empty()),
        releases_enabled: enabled("releases"),
        snapshots_enabled: enabled("snapshots"),
    }
}

/// Substitute `${...}` references in `raw` using `properties`, the
/// project coordinates (`${project.*}`/`${pom.*}`/`${parent.*}`), and
/// `settings.*` left verbatim. Unknown references stay verbatim.
fn interpolate(
    raw: &str,
    properties: &BTreeMap<String, String>,
    project_group: Option<&str>,
    project_version: Option<&str>,
) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find("${") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        match after.find('}') {
            Some(j) => {
                let key = &after[..j];
                let value = match key {
                    "project.groupId" | "pom.groupId" | "parent.groupId" => {
                        project_group.map(str::to_string)
                    }
                    "project.version" | "pom.version" | "parent.version" => {
                        project_version.map(str::to_string)
                    }
                    "project.artifactId" | "pom.artifactId" => None,
                    "project.name" | "pom.name" => properties.get("project.name").cloned(),
                    _ => properties.get(key).cloned(),
                };
                match value {
                    Some(v) => out.push_str(&v),
                    None => {
                        out.push_str("${");
                        out.push_str(key);
                        out.push('}');
                    }
                }
                rest = &after[j + 1..];
            }
            None => {
                out.push_str("${");
                out.push_str(after);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const POM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <parent>
    <groupId>com.example</groupId>
    <artifactId>parent</artifactId>
    <version>1.0</version>
  </parent>
  <artifactId>app</artifactId>
  <packaging>jar</packaging>
  <name>Example App</name>
  <properties>
    <junit.version>5.10.0</junit.version>
    <project.build.sourceEncoding>UTF-8</project.build.sourceEncoding>
  </properties>
  <modules>
    <module>lib</module>
    <module>missing</module>
  </modules>
  <dependencies>
    <dependency>
      <groupId>junit</groupId>
      <artifactId>junit</artifactId>
      <version>${junit.version}</version>
      <scope>test</scope>
    </dependency>
    <dependency>
      <groupId>com.google.guava</groupId>
      <artifactId>guava</artifactId>
      <version>33.0.0-jre</version>
      <exclusions>
        <exclusion><groupId>com.google.code.findbugs</groupId><artifactId>jsr305</artifactId></exclusion>
      </exclusions>
    </dependency>
  </dependencies>
  <dependencyManagement>
    <dependencies>
      <dependency><groupId>g</groupId><artifactId>a</artifactId><version>2.0</version></dependency>
    </dependencies>
  </dependencyManagement>
  <profiles>
    <profile>
      <id>fast</id>
      <activation><activeByDefault>true</activeByDefault></activation>
      <dependencies>
        <dependency><groupId>p</groupId><artifactId>q</artifactId><version>1</version></dependency>
      </dependencies>
    </profile>
  </profiles>
  <build>
    <plugins>
      <plugin><groupId>org.apache.maven.plugins</groupId><artifactId>maven-compiler-plugin</artifactId><version>3.13.0</version></plugin>
    </plugins>
  </build>
  <repositories>
    <repository><id>central</id><url>https://repo.maven.apache.org/maven2</url></repository>
  </repositories>
</project>"#;

    fn parse_pom(text: &str) -> MavenModel {
        let root = parse_xml(text).unwrap();
        build_model(Path::new("pom.xml"), Path::new("."), &root)
    }

    #[test]
    fn parses_coordinates_and_parent_fallback() {
        let m = parse_pom(POM);
        assert_eq!(m.artifact_id.as_deref(), Some("app"));
        assert_eq!(m.group_id.as_deref(), Some("com.example")); // parent fallback
        assert_eq!(m.version.as_deref(), Some("1.0")); // parent fallback
        assert_eq!(m.packaging, "jar");
        assert_eq!(m.name.as_deref(), Some("Example App"));
        let p = m.parent.unwrap();
        assert_eq!(p.artifact_id.as_deref(), Some("parent"));
    }

    #[test]
    fn parses_dependencies_with_interpolation() {
        let m = parse_pom(POM);
        let junit = m
            .dependencies
            .iter()
            .find(|d| d.artifact_id == "junit")
            .unwrap();
        assert_eq!(junit.version.as_deref(), Some("5.10.0"));
        assert_eq!(junit.scope, "test");
        assert_eq!(junit.section, DepSection::Dependencies);
        let guava = m
            .dependencies
            .iter()
            .find(|d| d.artifact_id == "guava")
            .unwrap();
        assert_eq!(guava.exclusions, vec!["com.google.code.findbugs:jsr305"]);
        assert_eq!(guava.dep_type, "jar");
        assert!(m
            .dependencies
            .iter()
            .any(|d| d.section == DepSection::DependencyManagement));
        assert!(m.profiles[0]
            .dependencies
            .iter()
            .any(|d| d.artifact_id == "q" && d.section == DepSection::ProfileDependencies));
        assert_eq!(m.profiles.len(), 1);
        assert_eq!(m.profiles[0].id, "fast");
    }

    #[test]
    fn parses_modules_plugins_repos() {
        let m = parse_pom(POM);
        assert_eq!(m.modules, vec!["lib", "missing"]);
        assert!(m.unmatched_modules.contains(&"missing".to_string()));
        assert_eq!(m.build_plugins.len(), 1);
        assert_eq!(m.build_plugins[0].artifact_id, "maven-compiler-plugin");
        assert_eq!(m.repositories.len(), 1);
        assert_eq!(
            m.repositories[0].url.as_deref(),
            Some("https://repo.maven.apache.org/maven2")
        );
        assert!(m.properties.contains_key("junit.version"));
    }

    #[test]
    fn interpolates_project_properties() {
        let m = parse_pom(POM);
        assert_eq!(m.group_id.as_deref(), Some("com.example"));
        // ${project.groupId} in a dependency version resolves.
        let text = POM.replace(
            "<version>33.0.0-jre</version>",
            "<version>${project.groupId}</version>",
        );
        let m2 = parse_pom(&text);
        let guava = m2
            .dependencies
            .iter()
            .find(|d| d.artifact_id == "guava")
            .unwrap();
        assert_eq!(guava.version.as_deref(), Some("com.example"));
    }

    #[test]
    fn rejects_malformed_xml() {
        assert!(parse_xml("<project><unclosed>").is_err());
    }

    // ----- hostile-input hardening (roadmap 4.4) -----

    #[test]
    fn deep_xml_nesting_is_bounded() {
        let depth = MAX_XML_DEPTH + 8;
        let mut src = String::new();
        for _ in 0..depth {
            src.push_str("<a>");
        }
        src.push('x');
        for _ in 0..depth {
            src.push_str("</a>");
        }
        assert!(parse_xml(&src).is_err());
    }
}
