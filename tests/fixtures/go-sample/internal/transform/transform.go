// Package transform provides record normalization helpers.
package transform

import "strings"

// Record is a normalized input line.
type Record struct {
	Text string
}

// Format renders the record for display.
func (r Record) Format() string {
	return strings.ToUpper(r.Text)
}

// TransformRecord trims and normalizes a raw input line.
func TransformRecord(s string) string {
	return strings.TrimSpace(s)
}
