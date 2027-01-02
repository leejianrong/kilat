.DEFAULT_GOAL := help
PW_DEV ?= $(HOME)/.local/pw-dev/usr/lib/x86_64-linux-gnu/pkgconfig
export PKG_CONFIG_PATH := $(PW_DEV):$(PKG_CONFIG_PATH)
# bindgen cannot find clang's stdbool.h on this box (libclang without its resource dir); gcc's copy works.
GCC_INC := $(wildcard /usr/lib/gcc/x86_64-linux-gnu/*/include/stdbool.h)
ifneq ($(GCC_INC),)
export BINDGEN_EXTRA_CLANG_ARGS ?= -I$(dir $(firstword $(GCC_INC)))
endif

help: ## list targets
	@grep -E '^[a-z-]+:.*##' $(MAKEFILE_LIST) | sed 's/:.*## /\t/'

check: ## fast gate: fmt, clippy, tests (what pre-push and CI run)
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace

build: ## debug build
	cargo build --workspace

package: ## release build and dist/kilat-VERSION-linux-ARCH.tar.gz with its checksum
	cargo build --release -p kilat
	scripts/package

deny: ## licence and advisory check (needs cargo-deny)
	cargo deny check licenses advisories

hooks: ## install the pre-push hook
	install -m 755 scripts/pre-push .git/hooks/pre-push

TESTENV := kilat-testenv-run

testenv-build: ## build the headless GNOME test image
	podman build -q -t kilat-testenv testenv

testenv-up: build testenv-build ## start the test container (waits for the session)
	-podman rm -f -t0 $(TESTENV) >/dev/null 2>&1
	podman run --rm -d --name $(TESTENV) -v "$(CURDIR)/target/debug/kilat:/usr/local/bin/kilat:ro" \
	  -v "$(CURDIR)/testenv:/testenv:ro" kilat-testenv sleep 3600 >/dev/null
	@until podman exec $(TESTENV) test -f /tmp/session.env && podman exec $(TESTENV) bash -c '. /tmp/session.env; busctl --user list | grep -q org.freedesktop.portal.Desktop'; do sleep 1; done; sleep 4

testenv-x11: ## V5: X11 session in a container (Xvfb + openbox, no PipeWire): a build without the wayland feature types into the sink
	PKG_CONFIG_PATH=/nonexistent cargo build -q --no-default-features -p kilat --target-dir target/x11-only
	podman build -q -t kilat-testenv-x11 -f testenv/Containerfile.x11 testenv
	-podman rm -f -t0 $(TESTENV)-x11 >/dev/null 2>&1
	podman run --rm -d --name $(TESTENV)-x11 -v "$(CURDIR)/target/x11-only/debug/kilat:/usr/local/bin/kilat:ro" \
	  -v "$(CURDIR)/testenv:/testenv:ro" kilat-testenv-x11 sleep 3600 >/dev/null
	@until podman exec $(TESTENV)-x11 test -f /tmp/session.env; do sleep 1; done; sleep 2
	podman exec $(TESTENV)-x11 /testenv/x11_check.sh && podman exec $(TESTENV)-x11 /testenv/drag_check.sh; rc=$$?; podman rm -f -t0 $(TESTENV)-x11 >/dev/null 2>&1; exit $$rc

testenv-down: ## stop the test container
	-podman rm -f -t0 $(TESTENV) >/dev/null 2>&1

testenv-typing: testenv-up ## V1 demo: consent, capture, click and type 5 fresh sessions in the container
	podman exec $(TESTENV) /testenv/typing_check.sh; rc=$$?; $(MAKE) -s testenv-down; exit $$rc

testenv-drag: testenv-up ## V8: a drag reaches a real app as press, motion and release (Wayland container)
	podman exec $(TESTENV) /testenv/drag_check.sh; rc=$$?; $(MAKE) -s testenv-down; exit $$rc

testenv-run: testenv-up ## V2 demo: `kilat run` with a scripted fake model drives the real backend
	podman exec $(TESTENV) /testenv/run_check.sh; rc=$$?; $(MAKE) -s testenv-down; exit $$rc

testenv-eval: testenv-up ## V2: `kilat eval` runs the container suite against the scripted fake model
	podman exec $(TESTENV) /testenv/eval_check.sh; rc=$$?; $(MAKE) -s testenv-down; exit $$rc

testenv-daemon: testenv-up ## V4: the daemon API on the real backend (start, events, confirm, one active session, stop)
	podman exec $(TESTENV) /testenv/daemon_check.sh; rc=$$?; $(MAKE) -s testenv-down; exit $$rc

testenv-keyring: testenv-up ## V4: the API key is stored in the keyring only and reaches the model, never a file
	podman exec $(TESTENV) /testenv/keyring_check.sh; rc=$$?; $(MAKE) -s testenv-down; exit $$rc

testenv-gate: testenv-up ## V3: a risky action is held until a yes; a no or no answer leaves the screen untouched
	podman exec $(TESTENV) /testenv/gate_check.sh; rc=$$?; $(MAKE) -s testenv-down; exit $$rc

BENCH_PY = $(or $(wildcard $(HOME)/.local/share/kilat-bench/venv/bin/python),python3)
bench-test: ## perception benchmarks: unit tests for scoring, ground truth and the harness (no setup needed)
	$(BENCH_PY) bench/test_bench.py

bench-setup: ## perception benchmarks: user-level Python env with onnxruntime and RapidOCR (PyPI only, no model weights)
	bench/setup.sh

bench-capture: ## perception benchmarks: screenshots + AT-SPI ground truth from the VM on Xorg at 1920x1080
	bench/capture.sh $(RES)

bench: ## perception benchmarks: make bench ENGINE=rapidocr [THREADS="4 8"] [RUNS=3]; engines: null truth rapidocr yolo_onnx llamacpp
	@for t in $(or $(THREADS),4); do $(BENCH_PY) bench/harness.py run $(or $(ENGINE),null) --threads $$t --runs $(or $(RUNS),3) $(if $(TAG),--tag=$(TAG)); done

bench-report: ## perception benchmarks: markdown table of every result plus the D0 verdict
	$(BENCH_PY) bench/harness.py report

vm-up: ## boot the KVM desktop VM (restores the snapshot in seconds; the first run installs the desktop, ~15 min)
	testenv/vm.sh up

vm-snapshot: build ## one time after the first vm-up: approve screen sharing, then save the guest so vm-up resumes in seconds
	testenv/vm.sh snapshot

vm-eval: build ## app eval suite on the VM (SUITE=suite-apps or suite-hard): fake-model baseline 0 passes, oracle every task ok
	SUITE=$(or $(SUITE),suite-apps) testenv/vm_eval_check.sh

vm-record: build ## replay the recorded Calculator run against a pinned semula image (make vm-record MODE=record to record anew)
	testenv/vm_semula.sh $(or $(MODE),replay)

vm-haiku: build ## first cut before paid runs: kilat in the VM with a Haiku subagent as the model via semula: make vm-haiku TASKS="h7 x4" [TEXT_ONLY=1 for no image]
	TEXT_ONLY=$(TEXT_ONLY) testenv/vm_haiku.sh "$(TASKS)"

vm-matrix: build ## score models on the VM app suite, one boot: make vm-matrix MODELS="deepseek/deepseek-v4.1-flash-1214 qwen/qwen4-35b-a3b" REPEAT=3
	REPEAT=$(or $(REPEAT),3) testenv/vm_matrix.sh $(MODELS)

vm-down: ## shut the VM down
	testenv/vm.sh down

win-up: ## Windows 11 VM: resume the snapshot (first time: testenv/vm-win.sh install ISO, then up, then snapshot)
	testenv/vm-win.sh up warm

win-down: ## shut the Windows VM down
	testenv/vm-win.sh down

app-demo: build ## desktop app demo on a private display with a fake model: screenshots in dist/app-demo (KEEP=1 keeps it up on :98)
	cd app && cargo build
	scripts/app-demo

app-window-check: build ## the app's window modes and pin, saved across restarts, on a private display
	cd app && cargo build
	scripts/app-window-check

app-stop-check: build ## the global stop key ends a run while the app has no focus, on a private display
	cd app && cargo build
	scripts/app-stop-check

app-seethrough-check: build ## the agent's screenshot shows the desktop under the app, not the app, on a private display
	cd app && cargo build
	scripts/app-seethrough-check

app-steer-check: build ## a message sent to a running task reaches it as a steered event, on a private display
	cd app && cargo build
	scripts/app-steer-check

app-approve-check: build ## a held click shows a ringed crop; Enter allows and Esc denies, from the pill, on a private display
	cd app && cargo build
	scripts/app-approve-check

app-meter-check: build ## spend shown in the app, a cost cap that stops the task, a model picker, on a private display
	cd app && cargo build
	scripts/app-meter-check

app-video: build ## record the app story (task, steps, confirm dialog, Deny) as dist/app-demo/kilat-demo.mp4, silent with captions
	cd app && cargo build
	scripts/app-video

win-eval: ## Windows suite on the VM: fake-model baseline 0/4, then oracle 4/4. make win-eval EXE=path/to/kilat.exe (from CI's kilat-windows artifact)
	testenv/win_eval_check.sh $(EXE)

.PHONY: bench-test bench-setup bench-capture bench bench-report help check deny hooks build package testenv-drag testenv-x11 testenv-build testenv-up testenv-down testenv-typing testenv-run testenv-eval testenv-gate testenv-keyring testenv-daemon vm-up vm-snapshot vm-eval vm-matrix vm-down vm-record vm-haiku archive-runs win-up win-down win-eval app-demo app-window-check app-stop-check app-seethrough-check app-steer-check app-approve-check app-meter-check app-video

# Tar every run's traces and screenshots into dist/archive/ (kept out of git: frames are screenshots).
archive-runs:
	@mkdir -p dist/archive && f=dist/archive/runs-$$(date +%Y%m%d-%H%M%S).tgz && tar czf $$f --exclude=semula-data --exclude=dist/archive dist/haiku dist/runs 2>/dev/null; ls -lh $$f
