/* Loaded over USB into free RAM and called by the boot ROM, on the ROM's stack. */
MEMORY { RAM : ORIGIN = 0x80C000, LENGTH = 16K - 256 } /* then the report of `inputs` */
ENTRY(entry)
SECTIONS {
    .text : { KEEP(*(.text.entry)) *(.text .text.*) } > RAM
    .rodata : { *(.rodata .rodata.*) } > RAM
    /* Loaded with their zeros: nothing clears the memory here. */
    .data : { *(.data .data.*) *(.bss .bss.* COMMON) } > RAM
    /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) *(.comment) }
}
