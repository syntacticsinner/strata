# Adversarial fixture (capability X38): Python constructs that defeat
# static name resolution — dynamic attribute access, exec/eval,
# module-level __getattr__, decorators, and *args/**kwargs fan-out.

import os
import sys

_registry = {}


def register(name):
    def deco(fn):
        _registry[name] = fn
        return fn
    return deco


@register("alpha")
def alpha(x, *args, **kwargs):
    return x


@register("beta")
def beta(**kw):
    return kw.get("v", 0)


def __getattr__(name):
    # Module-level dynamic attribute: any `mod.<name>` resolves here.
    if name.startswith("dyn_"):
        return lambda *a, **k: (name, a, k)
    raise AttributeError(name)


def dispatch_dynamic(which, *args, **kwargs):
    target = _registry.get(which) or globals().get(which)
    if target is None:
        return eval("None")
    return target(*args, **kwargs)


def reflective_call(obj, method_name, *args):
    return getattr(obj, method_name)(*args)


def exec_probe(source, env=None):
    local = {} if env is None else env
    exec(source, globals(), local)
    return local


def setattr_probe(obj, name, value):
    setattr(obj, name, value)
    return getattr(obj, name)


def os_env_probe(key, default=None):
    return os.environ.get(key, os.getenv(key, default))
