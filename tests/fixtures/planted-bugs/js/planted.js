// Planted-bug fixture for `strata eval` (X36). Each function carries
// one deliberately injected defect; expectations live in ../expect.toml.

function deadStoreJs() {
    let jsDead = 1;
    jsDead = 2;
    return 0;
}

function unusedVarJs() {
    const jsUnused = 42;
    return 0;
}

function maybeUninitJs(flag) {
    let jsMaybe;
    if (flag) {
        jsMaybe = 1;
    }
    return jsMaybe;
}

function taintJs(user) {
    const jsTaint = String(user);
    return jsTaint.length + 1;
}
