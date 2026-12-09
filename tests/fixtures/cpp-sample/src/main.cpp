// Sample C++ translation unit for the strata cpp frontend fixture.

#include <vector>
#include "util.h"

namespace ns {

// Clamp a value into [lo, hi].
int clamp(int value, int lo, int hi) {
    if (value < lo) {
        return lo;
    }
    if (value > hi) {
        return hi;
    }
    return value;
}

}

// A small widget with an out-of-line method definition.
class Widget {
public:
    // The wrapped value.
    int value;

    explicit Widget(int v);
    virtual ~Widget();

    int compute(double x) const;

private:
    static int count;
};

Widget::Widget(int v) : value(v) {}

Widget::~Widget() {}

int Widget::compute(double x) const {
    return clamp(value, 0, 100) + (int)x;
}

// Identity template used by main.
template <typename T>
T identity(T v) {
    return v;
}

// File-scope state.
static const int LIMIT = 10;
int scores[4];

int main() {
    Widget w(3);
    std::vector<int> values{1, 2, 3};
    int total = w.compute(1.5) + identity<int>(LIMIT) + ns::clamp(scores[0], 0, 5);
    return total;
}
