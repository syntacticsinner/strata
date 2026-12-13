// Adversarial fixture (capability X38): JavaScript constructs that
// defeat static call resolution — eval, computed member access,
// dynamic require, Function constructor, and prototype patching.

const handlers = {};

export function register(name, fn) {
  handlers[name] = fn;
}

export function dispatch(name, ...args) {
  const fn = handlers[name] ?? globalThis[name];
  return typeof fn === "function" ? fn(...args) : undefined;
}

export function reflective(obj, method, ...args) {
  return obj[method](...args);
}

export function evalProbe(src) {
  return eval(src);
}

export function functionProbe(src, ...args) {
  return new Function("return (" + src + ")")()(...args);
}

export async function dynamicImport(path) {
  const mod = await import(path);
  return mod.default ?? mod;
}

export function patchProto(Ctor, name, fn) {
  Ctor.prototype[name] = fn;
}
