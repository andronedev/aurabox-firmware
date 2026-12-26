/*
 * RAM program for the Aurabox USB boot mode: makes one block of 4 KB of the flash hold
 * what is in RAM, and reads it back. It refuses every block that is not ours: the boot
 * code, the test of the buttons and the settings of the original cannot be reached.
 */
#define NO_ENTRY
#include "flash_reader.c"

#define DATA (PARAMS + 32) /* in: address of the block, address of the data; out: status, erased, written */
#define REFUSED 3u
#define NOT_ALLOWED 4u /* the chip did not accept to be written */
#define DIFFERENT 5u   /* it does not hold what was written */
#define PROTECTED 6u

#define BLOCK 0x1000u
#define PATCHED 0x083000u
#define OURS 0x1D0000u
#define OURS_END 0x200000u

static u32 replace(u32 address, u32 from);

/* First: the box starts at the first byte. */
void flash_writer(void)
{
	u32 ctrl = rd(SPI_CTRL), mux = rd(PINMUX);

	wr(DATA + 8, RUNNING);
	wr(DATA + 12, 0);
	wr(DATA + 16, 0);
	wr(SPI_CTRL, 0x1352);
	wr(SPI_TX_DMA, 0);
	wr(SPI_RX_DMA, 0);
	wr(PINMUX, (mux & ~0x3300u) | 0x2200);
	u32 status = replace(rd(DATA), rd(DATA + 4));
	stop();
	wr(PINMUX, mux);
	wr(SPI_CTRL, ctrl);
	wr(DATA + 8, status);
}

/* Up to 4 bytes, then the first ones of the answer. */
static u32 ask(u32 word, u32 bytes, u32 *answer)
{
	u32 ok = start(word, bytes) && (!answer || receive(answer));
	stop();
	return ok;
}

static u32 wait_ready(void)
{
	u32 status;
	for (u32 i = 0; i < 200000; i++) {
		if (!ask(0x05, 1, &status))
			return 0;
		if (!(status & 1))
			return 1;
	}
	return 0;
}

static u32 allow(void)
{
	u32 status;
	return ask(0x06, 1, 0) && ask(0x05, 1, &status) && (status & 2);
}

static u32 write_page(u32 address, u32 from)
{
	if (!allow())
		return 0;
	if (!start(0x02000000u | address, 4))
		return 0;
	wr(SPI_CTRL, rd(SPI_CTRL) | 2);
	for (u32 i = 0; i < 256; i++) {
		wr(SPI_COUNT, 1);
		wr(SPI_TX, (rd(from + (i & ~3u)) >> (8 * (i & 3))) & 0xFF);
		if (!wait_done())
			return 0;
	}
	stop();
	return wait_ready();
}

/* Whether the block holds the data, or only erased bytes when `from` is 0. */
static u32 holds(u32 address, u32 from)
{
	u32 word, same = 1;
	if (!start(0x03000000u | address, 4))
		return 0;
	for (u32 i = 0; i < BLOCK; i += 4)
		if (!receive(&word) || word != (from ? rd(from + i) : 0xFFFFFFFFu)) {
			same = 0;
			break;
		}
	stop();
	return same;
}

static u32 replace(u32 address, u32 from)
{
	u32 status;

	if (address % BLOCK || !(address == PATCHED || (address >= OURS && address < OURS_END)))
		return REFUSED;
	/* The box loses the first command after its start: ask until the boot code is seen. */
	for (u32 i = 0;; i++) {
		if (ask(0x03000020u, 4, &status) && status == 0x45505553u)
			break;
		if (i == 8)
			return TIMEOUT;
	}
	if (holds(address, from))
		return OK;
	if (!ask(0x05, 1, &status))
		return TIMEOUT;
	if (status & 0x7C)
		return PROTECTED;
	if (!holds(address, 0)) {
		wr(DATA + 12, 1);
		if (!allow())
			return NOT_ALLOWED;
		if (!ask(0x20000000u | address, 4, 0) || !wait_ready())
			return TIMEOUT;
	}
	for (u32 page = 0; page < BLOCK; page += 256) {
		if (!write_page(address + page, from + page)) {
			stop();
			return NOT_ALLOWED;
		}
		wr(DATA + 16, page + 256);
	}
	return holds(address, from) ? OK : DIFFERENT;
}
