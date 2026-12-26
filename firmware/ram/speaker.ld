/* The whole firmware, loaded over USB into free RAM and called by the boot ROM, on
   the ROM's stack, which starts at 0x826F00 and goes down. */
MEMORY {
    /* 0x800000: vectors. */
    STACKS : ORIGIN = 0x800020, LENGTH = 0x3E0
    /* 0x800400: table of pages, src/cpu.rs of `board`. */
    LOW : ORIGIN = 0x800800, LENGTH = 0x3600
    SAVED : ORIGIN = 0x803E00, LENGTH = 0xBC
    /* 0x803EBC: count of crashes. 0x803EC0: where the program comes from. 0x803EC4 to
       0x804000: start/load.s, for a new start after a crash. */
    /* 0x804000: table of sections. */
    RAM : ORIGIN = 0x804040, LENGTH = 0x825E00 - 0x804040
    /* After the buffers of the serial port, the sound and USB.  */
    TOP : ORIGIN = 0x827600, LENGTH = 0xA00
}
ENTRY(entry)
SECTIONS {
    .stacks (NOLOAD) : { *(.stacks) } > STACKS
    .sent (NOLOAD) : { *(.sent) *(.page) } > TOP
    .place (NOLOAD) : { KEEP(*(.place)) } > LOW
    .lines (NOLOAD) : { *(.lines) } > LOW
    .zeroed (NOLOAD) : { zeroed_start = .; *(.zeroed) *(.bss .bss.* COMMON) . = ALIGN(4); zeroed_end = .; } > LOW
    .saved (NOLOAD) : { KEEP(*(.saved)) } > SAVED
    .text : { code_start = .; KEEP(*(.text.entry)) *(.text .text.*) code_end = .; } > RAM
    .rodata : { *(.rodata .rodata.*) } > RAM
    .data : { *(.data .data.*) . = ALIGN(4); } > RAM
    /* Code for the memory below, copied there by the start: it is loaded where the log and
       the stack come after. */
    low_load = ADDR(.data) + SIZEOF(.data);
    .low : AT(low_load) { low_start = .; *(.low) . = ALIGN(4); low_end = .; } > LOW
    /* `late` starts at zero, as `zeroed` does, where there is no room for it below. */
    .log (NOLOAD) : { late_start = .; *(.late) . = ALIGN(4); late_end = .; *(.log) . = ALIGN(4); program_end = .; } > RAM
    /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) *(.comment) }
}
