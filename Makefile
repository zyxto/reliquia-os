.PHONY: rust-test rust-build rootfs image test-qemu run-tty fase0 clean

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

run-tty:
	./tests/run-qemu-interactive.sh

fase0: rust-test rootfs image test-qemu

clean:
	rm -rf out/
