ENTRY(_start)
PHDRS { code PT_LOAD FLAGS(5); }
SECTIONS {
    . = 0x8000002000;
    .text : { *(.text .text.* .ltext .ltext.*) *(.rodata .rodata.* .lrodata .lrodata.*) *(.got .got.*) *(.data.rel.ro .data.rel.ro.*) } :code
    /DISCARD/ : { *(.eh_frame*) *(.comment) *(.note*) }
}
