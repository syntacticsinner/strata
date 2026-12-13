// Adversarial fixture (capability X38): Go constructs that defeat
// static call resolution — reflect.Value calls, interface{} type
// switches, func values, init side effects, and go statements.
package main

import (
	"fmt"
	"reflect"
)

var registry = map[string]interface{}{}

func init() {
	registry["seed"] = func(x int) int { return x + 1 }
}

func Register(name string, fn interface{}) {
	registry[name] = fn
}

func Dispatch(name string, args ...interface{}) interface{} {
	switch v := registry[name].(type) {
	case func(int) int:
		return v(0)
	case func(...interface{}) interface{}:
		return v(args...)
	default:
		return nil
	}
}

func ReflectiveCall(v interface{}, method string, args ...interface{}) []interface{} {
	rv := reflect.ValueOf(v).MethodByName(method)
	if !rv.IsValid() {
		return nil
	}
	in := make([]reflect.Value, len(args))
	for i, a := range args {
		in[i] = reflect.ValueOf(a)
	}
	out := rv.Call(in)
	res := make([]interface{}, len(out))
	for i, o := range out {
		res[i] = o.Interface()
	}
	return res
}

func GoStatement(f func()) {
	go f()
}

func main() {
	fmt.Println(Dispatch("seed"))
}
