// Command gosample demonstrates the Strata Go frontend fixture.
package main

import (
	"fmt"

	"example.com/gosample/internal/transform"
)

// main reads nothing and prints a transformed record.
func main() {
	line := transform.TransformRecord("  hello  ")
	fmt.Println(line)
	helper()
}

func helper() {
	fmt.Println("done")
}
