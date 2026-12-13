// Adversarial fixture (capability X38): constructs Strata's Rust
// frontend is expected to under-approximate — macro-generated items,
// include!-assembled sources, cfg-gated code, and heavy generics.
// The fixture exists to exercise parser robustness and known
// limitations, not to compile cleanly under every feature set.

macro_rules! gen_accessors {
    ($name:ident, $field:ident, $ty:ty) => {
        pub fn $name(&self) -> $ty {
            self.$field.clone()
        }
        pub fn concat_name() -> &'static str {
            concat!(stringify!($name), "_suffix")
        }
    };
}

macro_rules! dispatch {
    ($e:expr, $($p:pat => $r:expr),+ $(,)?) => {
        match $e {
            $($p => $r),+
        }
    };
}

pub struct Widget<T> {
    inner: T,
    cache: Vec<T>,
}

impl<T: Clone + Default> Widget<T> {
    gen_accessors!(get_inner, inner, T);
    gen_accessors!(get_cached, cache, Vec<T>);
}

include!("generated.rs");

#[cfg(feature = "nightly-only")]
pub fn nightly_probe() -> usize {
    let _ = env!("STRATA_FIXTURE_BUILD");
    0
}

pub fn route(kind: u8) -> u8 {
    dispatch!(kind,
        0 => 10,
        1 => 20,
        _ => unreachable!(),
    )
}

pub fn nested_macro() -> u32 {
    macro_rules! inner {
        () => { 41u32 + 1 };
    }
    inner!()
}

pub fn opaque_generics<A, B>(a: A, b: B) -> usize
where
    A: IntoIterator,
    B: std::fmt::Debug,
{
    let _ = format!("{:?}", b);
    a.into_iter().count()
}
