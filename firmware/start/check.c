/*
 * Read from the flash into the stack by `hook.s`, while the original application starts.
 * Returns, and the original goes on, unless our program is whole and wanted: then it
 * hands over to `load.s` and never comes back. Runs at any address.
 */
typedef unsigned int u32;

#define PAGE 256
#define LOAD ((u32 *)0x803EC4)
#define LOAD_WORDS 79
#define FIRST_PAGE 0x1D00u
#define LIGHT 2 /* its pin: high when pressed */

/* Of the original boot code, which is still in place. */
#define read_pages ((u32 (*)(u32 page, void *out, u32 count))(0x800D2E + 1))
#define pin_is_high ((u32 (*)(u32 pin))(0x803510 + 1))
#define interrupts_off ((void (*)(void))(0x801D90 + 1))
#define write_back ((void (*)(void))0x803390)
#define forget_instructions ((void (*)(u32))0x803388)
/* Of the original application. */
#define stop_watchdog ((void (*)(void))(0x8996FC + 1))

/* Filled by tools/image.py: the program, then `load.s`, from the page 0x1D02. */
__attribute__((section(".head"), used)) const u32 magic = 0x31525541;

#define REGISTER(address) (*(volatile u32 *)(address))

/* USB boot is where our program is used to start: the same clocks, no timer, no interrupt. */
static inline __attribute__((always_inline)) void as_after_usb_boot(void)
{
	REGISTER(0x40004C) = 0;
	REGISTER(0x400018) = 0;
	REGISTER(0x40001C) = 0;
	REGISTER(0x40000C) = 0xFE63;
	REGISTER(0x410000) = 0x02700020;
	REGISTER(0x41002C) = 0;
	/* 240 MHz, halved twice; bit 12 asks for the change and falls when it is done. */
	REGISTER(0x400004) = 0x0802100F;
	while (REGISTER(0x400004) & 0x1000)
		;
}

static inline __attribute__((always_inline)) u32 add(u32 sum, const u32 *words, u32 count)
{
	for (u32 i = 0; i < count; i++)
		sum = (sum << 1 | sum >> 31) + words[i];
	return sum;
}

__attribute__((section(".entry"), noinline)) void check(void)
{
	u32 page[PAGE / 4], load[2 * PAGE / 4];

	if (pin_is_high(LIGHT))
		return;
	/* The code of `load.s`, then the length and the sum of the program, then their own sum. */
	if (!read_pages(FIRST_PAGE + 2, load, 2) || add(0, load, LOAD_WORDS) != load[LOAD_WORDS])
		return;
	u32 left = load[LOAD_WORDS - 2] / 4, sum = 0;
	for (u32 at = FIRST_PAGE + 16; left; at++) {
		u32 count = left < PAGE / 4 ? left : PAGE / 4;
		if (!read_pages(at, page, 1))
			return;
		sum = add(sum, page, count);
		left -= count;
	}
	if (sum != load[LOAD_WORDS - 1])
		return;
	stop_watchdog();
	interrupts_off();
	as_after_usb_boot();
	for (u32 i = 0; i < LOAD_WORDS; i++)
		((volatile u32 *)LOAD)[i] = load[i];
	write_back();
	forget_instructions(0);
	((void (*)(void))LOAD)();
}
