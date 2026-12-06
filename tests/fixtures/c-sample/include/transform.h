/* Public record-transformation API. */
#ifndef TRANSFORM_H
#define TRANSFORM_H

/* A normalized input record. */
struct record {
	const char *text;
};

/* transform_record trims and normalizes a raw input line. */
const char *transform_record(const char *s);

#endif
