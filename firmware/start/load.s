@ Lives at 0x803EC4: puts our program from the flash into the RAM and starts it. The
@ program comes back here after a crash. Ends with the length and the sum of the program.
    .syntax unified
    .cpu arm926ej-s
    .arm
    .macro wait                     @ until the byte or the word has passed
9:  ldr r0, [r5, #4]
    tst r0, #0x100
    beq 9b
    .endm
    .section .load, "ax"
load:
    msr cpsr_c, #0xD3               @ supervisor, no interrupts
1:  mrc p15, 0, apsr_nzcv, c7, c14, 3
    bne 1b                          @ the data cache, back to the RAM
    mov r0, #0
    mcr p15, 0, r0, c7, c10, 4
    mrc p15, 0, r1, c1, c0, 0
    bic r1, r1, #0x1000
    bic r1, r1, #0x5
    mcr p15, 0, r1, c1, c0, 0       @ caches and memory map off
    mcr p15, 0, r0, c7, c7, 0
    mcr p15, 0, r0, c8, c7, 0
    ldr sp, =0x826F00
    mov r4, #0x400000
    ldr r9, [r4, #0x74]             @ pins of the flash
    bic r1, r9, #0x3300
    orr r1, r1, #0x2200
    str r1, [r4, #0x74]
    add r5, r4, #0xA0000            @ its controller
again:
    ldr r6, =0x1352
    mov r2, #0
    str r2, [r5, #0x10]
    str r2, [r5, #0x14]
    orr r1, r6, #0x20
    str r1, [r5]
    ldr r2, =0x00101D03             @ read from 0x1D1000, first byte lowest
    mov r3, #4
2:  mov r0, #1
    str r0, [r5, #0x0C]
    and r0, r2, #0xFF
    str r0, [r5, #0x18]
    wait
    lsr r2, r2, #8
    subs r3, r3, #1
    bne 2b
    ldr r7, =0x804040
    ldr r8, length
    mov r2, #0
3:  bic r1, r6, #2
    orr r1, r1, #0x21
    str r1, [r5]
    mov r0, #4
    str r0, [r5, #0x0C]
    wait
    ldr r0, [r5, #0x1C]
    bic r1, r1, #1
    str r1, [r5]
    str r0, [r7], #4
    add r2, r0, r2, ror #31
    subs r8, r8, #4
    bne 3b
    str r6, [r5]
    ldr r0, sum
    cmp r0, r2
    bne again
    str r9, [r4, #0x74]
    ldr r0, =0x48534C46             @ "FLSH": tells the program where it comes from
    ldr r1, =0x803EC0
    str r0, [r1]
    ldr pc, =0x804040
    .ltorg
    .org 77 * 4
length: .word 0
sum:    .word 0
