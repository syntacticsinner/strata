// Planted-bug fixture for `strata eval` (X36). Each function carries
// one deliberately injected defect; expectations live in ../expect.toml.

int compute_c(void) {
    return 1;
}

int dead_store_c(void) {
    int cs_dead = 1;
    cs_dead = 2;
    return 0;
}

int unused_var_c(void) {
    int cs_unused = compute_c();
    return 0;
}

int maybe_uninit_c(int flag) {
    int cs_maybe;
    if (flag) {
        cs_maybe = 1;
    }
    return cs_maybe;
}

int unreachable_c(void) {
    return 1;
    int cs_after = 2;
    return cs_after;
}

int taint_c(char *input) {
    int cs_taint = input[0];
    return cs_taint + 1;
}

