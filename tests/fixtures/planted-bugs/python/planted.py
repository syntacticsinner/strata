# Planted-bug fixture for `strata eval` (X36). Each function carries
# one deliberately injected defect; expectations live in ../expect.toml.

def compute():
    return 1


def dead_store_py():
    ps_dead = 1
    ps_dead = 2
    return None


def unused_var_py():
    ps_unused = compute()
    return 0


def maybe_uninit_py(flag):
    if flag:
        ps_maybe = 1
    return ps_maybe


def unreachable_py():
    return 1
    ps_after = 2
    return ps_after


def taint_py(user):
    ps_taint = str(user)
    return len(ps_taint)
