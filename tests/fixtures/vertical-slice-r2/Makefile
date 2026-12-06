# Vertical-slice fixture, revision 2.
# Semantic-diff counterpart to vertical-slice/ (roadmap 1.10).
# Vertical-slice fixture build.
# Orchestrates: codegen -> Rust build -> data transform -> Python report.
# Build a debug variant with: make PROFILE=debug

BUILD_DIR := build
PROFILE ?= release
APP_DIR := app
GEN_FILE := $(APP_DIR)/src/gen.rs
OUTPUT_FILE := $(BUILD_DIR)/records.jsonl
REPORT_SCRIPT := scripts/report.py
DATA_FILE := data/records.csv
CODEGEN_CONFIG := codegen/config.txt

.PHONY: all clean codegen build transform report

all: report

codegen: $(GEN_FILE)

$(GEN_FILE): codegen/greeting.rs.in $(CODEGEN_CONFIG)
	@mkdir -p $(APP_DIR)/src
	@NAME=$$(grep '^NAME=' $(CODEGEN_CONFIG) | cut -d= -f2-); \
	sed "s/@NAME@/$$NAME/" codegen/greeting.rs.in > $@
	@echo "generated $@"

build: codegen
	cd $(APP_DIR) && cargo build --profile $(PROFILE)

transform: build
	mkdir -p $(BUILD_DIR)
	$(APP_DIR)/target/$(PROFILE)/vertical-slice < $(DATA_FILE) > $(OUTPUT_FILE)

report: transform
	python3 $(REPORT_SCRIPT) $(OUTPUT_FILE)

clean:
	rm -rf $(BUILD_DIR) $(GEN_FILE) $(APP_DIR)/target
