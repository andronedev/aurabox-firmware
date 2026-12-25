@ What replaces a few bytes of the original application, all in the flash block 0x83000.
@ The original tests the buttons for USB boot before it needs anything of this block:
@ whatever happens here, a button held at power on still brings USB boot.
    .syntax unified
    .cpu arm926ej-s
    .thumb

@ At 0x89C4CC, a function the application calls first of all, and again later.
    .section .hook, "ax"
    ldr r3, [pc, #0]
    bx r3
    .word 0x89CCA0 + 1

@ At 0x89CCA0, over messages of the original that only show on a debug port.
    .section .stub, "ax"
stub:
    push {r0-r7, lr}
    mov r3, lr
    ldr r2, =0x8884B7               @ the first call, no other
    cmp r3, r2
    bne back
    ldr r0, =0x1D00                 @ page of 256 bytes
    sub sp, #256
    sub sp, #256
    mov r1, sp
    movs r2, #2
    ldr r3, =0x800D2F               @ read pages, in the original boot code
    blx r3
    ldr r0, [sp]
    ldr r1, =0x31525541             @ "AUR1"
    cmp r0, r1
    bne skip
    ldr r3, =0x803390               @ write the data cache back
    blx r3
    movs r0, #0
    ldr r3, =0x803388               @ empty the instruction cache
    blx r3
    mov r3, sp
    adds r3, #5
    blx r3
skip:
    add sp, #256
    add sp, #256
back:
    pop {r0-r7}
    pop {r3}
    mov lr, r3
    push {r3-r7, lr}                @ what the hook replaced
    ldr r7, =0x8058D8
    adds r5, r0, #0
    ldr r1, [r7]
    ldr r3, =0x89C4D4 + 1
    bx r3
    .ltorg
