/* Loaded over USB into free RAM and called by the boot ROM, on the ROM's stack. */
MEMORY { RAM : ORIGIN = 0x80C000, LENGTH = 16K - 64 } /* the last 64 bytes hold the report */
ENTRY(entry)
SECTIONS {
    .text : { KEEP(*(.text.entry)) *(.text .text.*) } > RAM
    .rodata : { *(.rodata .rodata.*) } > RAM
    .data : { *(.data .data.*) } > RAM
    .bss (NOLOAD) : { *(.bss .bss.* COMMON) } > RAM
    ASSERT(SIZEOF(.data) + SIZEOF(.bss) == 0, "statics are not initialised here")
    /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) *(.comment) }
}
