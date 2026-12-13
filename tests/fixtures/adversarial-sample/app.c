/* Adversarial fixture (capability X38): C constructs that defeat
 * static analysis — computed goto, _Generic selection, statement
 * expressions, macro-generated dispatch, and #include indirection. */
#include <stddef.h>

#define DISPATCH(op, a, b) \
    ((op) == 0 ? (a) : (op) == 1 ? (b) : -1)

#define GENERIC_MAX(x, y) \
    _Generic((x), \
        int: ({ int _x = (x), _y = (y); _x > _y ? _x : _y; }), \
        long: ({ long _x = (x), _y = (y); _x > _y ? _x : _y; }), \
        default: -1)

int computed_goto(int op) {
    static void *targets[] = { &&add, &&sub, &&mul };
    int a = 2, b = 3, r = 0;
    goto *targets[op % 3];
add:
    r = a + b;
    goto done;
sub:
    r = a - b;
    goto done;
mul:
    r = a * b;
done:
    return r;
}

int stmt_expr_probe(int x) {
    int y = ({ int t = x * 2; t + 1; });
    return y;
}

long generic_probe(int a, long b) {
    return GENERIC_MAX(a, b);
}

int macro_dispatch(int op) {
    return DISPATCH(op, 10, 20);
}
