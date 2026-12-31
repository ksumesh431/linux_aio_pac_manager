# Stays open until it is stopped, so a test can have a running app.
.globl _start
_start:
    mov $34, %eax
    syscall
    jmp _start
