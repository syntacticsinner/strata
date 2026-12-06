/* Command csample demonstrates the Strata C frontend fixture. */
#include <stdio.h>

#include "transform.h"

#define MAX_LINE 256

/* main prints a transformed record. */
int main(void) {
	char buf[MAX_LINE];
	const char *raw = "  hello  ";
	struct record rec;

	rec.text = transform_record(raw);
	printf("%s\n", rec.text);
	helper();
	return 0;
}

static void helper(void) {
	puts("done");
}
