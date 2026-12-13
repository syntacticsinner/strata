// Included by lib.rs via include! — represents code that only
// exists after macro/include expansion at compile time.

pub fn generated_helper(x: u64) -> u64 {
    x.wrapping_mul(0x9e3779b97f4a7c15)
}

macro_rules! impl_generated {
    ($t:ty) => {
        impl Default for $t {
            fn default() -> Self {
                Self::generated_helper(1) as Self
            }
        }
    };
}

pub struct Generated(u64);
impl_generated!(Generated);
