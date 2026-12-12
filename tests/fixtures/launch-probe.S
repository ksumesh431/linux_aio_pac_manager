# Minimal x86_64 launch probe for AppImage lifecycle tests.
# It creates ./launch-probe-ran in the working directory and exits 0.
# Build: as --64 -o launch-probe.o launch-probe.S && ld -o launch-probe launch-probe.o
    .global _start
    .text
_start:
    lea path(%rip), %rdi
    mov $2, %rax
    mov $0x241, %rsi
    mov $0644, %rdx
    syscall
    mov $60, %rax
    xor %rdi, %rdi
    syscall
    .section .rodata
path:
    .asciz "launch-probe-ran"
