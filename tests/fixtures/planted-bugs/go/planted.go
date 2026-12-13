// Planted-bug fixture for `strata eval` (X36). Each function carries
// one deliberately injected defect; expectations live in ../expect.toml.
package planted

func computeGo() int {
	return 1
}

func deadStoreGo() int {
	gsDead := 1
	gsDead = 2
	return 0
}

func unusedVarGo() int {
	gsUnused := computeGo()
	return 0
}

func taintGo(user string) int {
	gsTaint := len(user)
	return gsTaint + 1
}
