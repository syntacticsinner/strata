// Planted-bug fixture for `strata eval` (X36). Each function carries
// one deliberately injected defect detectable by a data-flow
// analysis; expectations live in ../expect.toml.

fn compute() -> i32 {
    1
}

fn dead_store_rust() {
    let mut rs_dead = 1;
    rs_dead = 2;
}

fn unused_var_rust() {
    let rs_unused = compute();
}

fn maybe_uninit_rust(flag: bool) -> i32 {
    let rs_maybe: i32;
    if flag {
        rs_maybe = 1;
    }
    rs_maybe
}

fn unreachable_rust() -> i32 {
    return 1;
    let rs_after = 2;
    rs_after
}

fn taint_rust(input: String) -> usize {
    let rs_taint = input.len();
    rs_taint + 1
}

fn dead_branch_rust(flag: bool) -> i32 {
    if false {
        return 99;
    }
    1
}
