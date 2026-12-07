.PHONY: rust-test rust-build rootfs image test-qemu test-fase1 test-fase1-core test-fase1-audio test-fase1-apt test-fase2 ui-demo run-tty fase0 fase1 fase2 clean

rust-test:
	cargo test --workspace

rust-build:
	cargo build --release --bin reliquia

rootfs:
	./build/build-rootfs.sh

image:
	./build/build-image.sh

test-qemu:
	python3 ./tests/qemu-fase0.py

test-fase1-core:
	python3 ./tests/qemu-fase1.py --suite core

test-fase1-audio:
	python3 ./tests/qemu-fase1.py --suite audio

test-fase1-apt:
	python3 ./tests/qemu-fase1.py --suite apt

test-fase1:
	python3 ./tests/qemu-fase1.py --suite all

test-fase2:
	cargo test -p reliquia-core -p reliquia-ui
	cargo build --release --bin reliquia
	./target/release/reliquia ui-demo --qa out/ui-qa

ui-demo:
	cargo run --release --bin reliquia -- ui-demo --bench

run-tty:
	./tests/run-qemu-interactive.sh

fase0: rust-test
	RELIQUIA_PROFILE=fase0 ./build/build-rootfs.sh
	RELIQUIA_PROFILE=fase0 ./build/build-image.sh
	python3 ./tests/qemu-fase0.py

fase1: rust-test
	RELIQUIA_PROFILE=fase1 ./build/build-rootfs.sh
	RELIQUIA_PROFILE=fase1 ./build/build-image.sh
	python3 ./tests/qemu-fase1.py --suite all

fase2: rust-test test-fase2

clean:
	rm -rf out/
