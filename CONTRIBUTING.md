# Contributing to Strata

Thank you for your interest in contributing to Strata! This document provides guidance for human contributors. For AI agents, see [`AGENTS.md`](AGENTS.md).

## Table of Contents

- [Development Setup](#development-setup)
- [Project Structure](#project-structure)
- [Development Workflow](#development-workflow)
- [Coding Standards](#coding-standards)
- [Testing](#testing)
- [Submitting Changes](#submitting-changes)
- [Getting Help](#getting-help)

## Development Setup

### Prerequisites

- Rust 1.82.0 or later (the workspace uses APIs stabilized after 1.75)
- Git
- GitHub CLI (gh) — optional but recommended
- An IDE or editor with Rust support (VS Code, IntelliJ IDEA, etc.)

### Setting up the repository

1. Fork the repository on GitHub
2. Clone your fork:
   ```bash
   git clone https://github.com/your-username/strata.git
   cd strata
   ```
3. Add the upstream remote:
   ```bash
   git remote add upstream https://github.com/syntacticsinner/strata.git
   ```
4. Install Rust toolchain:
   ```bash
   rustup update
   rustup component add clippy rustfmt
   ```

### Building the project

```bash
cargo build
```

### Running tests

```bash
cargo test
```

### Running linters

```bash
cargo clippy -- -D warnings
cargo fmt --check
```

To format code:
```bash
cargo fmt
```

## Project Structure

```
strata/
├── core/              # strata-core library (partial implementation)
├── frontends/         # strata-frontends library: Rust/Python/Go/C (partial)
├── cli/               # strata-cli library + `strata` binary (partial)
├── tests/             # Fixtures and integration tests
├── docs/              # Documentation
├── .github/           # CI workflows
├── Cargo.toml         # Workspace manifest
├── Cargo.lock         # Locked dependency versions
├── AGENTS.md          # Instructions for AI agents
├── CONTRIBUTING.md    # This file
├── LICENSE            # Apache-2.0 license
└── README.md          # Project overview
```

Planned subsystems such as `analysis/`, `storage/`, `concepts/`, `language-server/`, `plugins/`, `corpus/`, and `tools/` are documented in [`docs/repository-map.md`](docs/repository-map.md) but do not exist yet.

## Development Workflow

1. **Create a branch** from `main`:
   ```bash
   git checkout -b feature/your-feature-name
   # or
   git checkout -b fix/your-fix-name
   ```

2. **Make your changes** following the coding standards below

3. **Write tests** for your changes

4. **Run tests and linters**:
   ```bash
   cargo test
   cargo clippy -- -D warnings
   cargo fmt --check
   ```

5. **Commit your changes** using conventional commits:
   ```bash
   git commit -m "feat: add new feature"
   # or
   git commit -m "fix: handle edge case"
   ```

6. **Push to your fork**:
   ```bash
   git push origin feature/your-feature-name
   ```

7. **Create a pull request** on GitHub:
   ```bash
   gh pr create --title "feat: add new feature" --body "Description"
   ```

8. **Address review feedback** and update your PR

9. **Once approved**, your PR will be merged into `main`

## Coding Standards

### Rust Code Style

- Follow the official Rust style guide
- Use `cargo fmt` to format code
- Use `cargo clippy` with `-D warnings` to catch common mistakes
- Write clear, self-documenting code
- Add comments for non-obvious logic

### Conventional Commits

We use Conventional Commits for commit messages:

```
type(scope): description

[optional body]

[optional footer(s)]
```

**Types:**
- `feat`: New feature
- `fix`: Bug fix
- `docs`: Documentation changes
- `refactor`: Code refactoring
- `test`: Test changes
- `chore`: Maintenance tasks
- `ci`: CI/CD changes
- `build`: Build system changes
- `style`: Code style changes
- `perf`: Performance improvements

**Examples:**
```
feat(frontend): add Python frontend Tier 1 support
fix(parser): handle deeply nested structures safely
docs(readme): update installation instructions
```

### Documentation

- Document public APIs with Rustdoc comments
- Update relevant documentation when making changes
- Keep documentation in sync with code

## Testing

### Writing Tests

- Write unit tests for functions and modules
- Write integration tests for component interactions
- Include both positive and negative test cases
- Test edge cases and error conditions

### Test Organization

- Unit tests go in the same module as the code (in `mod tests` blocks)
- Integration tests go in `tests/` directory
- Use descriptive test names

### Running Tests

```bash
# Run all tests
cargo test

# Run specific test
cargo test test_name

# Run tests with output
cargo test -- --nocapture

# Run tests in release mode
cargo test --release
```

## Submitting Changes

### Pull Request Checklist

Before submitting a PR, ensure:

- [ ] Code follows the project's style guide
- [ ] Tests pass locally
- [ ] Clippy passes without warnings
- [ ] Code is formatted with `cargo fmt`
- [ ] Documentation is updated
- [ ] Commit messages follow conventional commits
- [ ] PR description includes relevant information

### Pull Request Process

1. Fill out the PR template
2. Link to related issues
3. Describe your changes clearly
4. Wait for CI checks to pass
5. Address review feedback
6. Once approved, maintainers will merge

### Review Guidelines

Reviewers will check:
- Code quality and style
- Test coverage
- Documentation
- Alignment with project goals
- Potential issues or edge cases

## Getting Help

### Documentation

- [`README.md`](README.md) — Project overview
- [`AGENTS.md`](AGENTS.md) — AI agent instructions
- [`docs/architecture/`](docs/architecture/) — Architecture documentation
- [`docs/development/`](docs/development/) — Development process

### Issues

- Use GitHub issues to report bugs or request features
- Check existing issues before creating new ones
- Use the provided issue templates

### Discussions

- Use GitHub Discussions for questions and ideas (if enabled for the repository)
- Be respectful and constructive

### Communication

- Be patient with review times
- Ask questions if something is unclear
- Help others when you can

## License

By contributing, you agree that your contributions will be licensed under the Apache License, Version 2.0.

## Acknowledgments

Thank you for contributing to Strata!
