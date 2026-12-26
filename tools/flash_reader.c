/*
 * RAM program for the Aurabox USB boot mode: reads the SPI flash into RAM and
 * returns to the boot ROM. The only flash opcodes are 0x9F (read the
 * identifier) and 0x03 (read data). Register use follows the boot ROM's own
 * reader at 0x0E18 and 0x0EA8, with bounded waits.
 */
typedef unsigned int u32;

#ifdef HOST_TEST
extern u32 rd(u32 a);
extern void wr(u32 a, u32 v);
#else
static inline __attribute__((always_inline)) u32 rd(u32 a) { return *(volatile u32 *)a; }
static inline __attribute__((always_inline)) void wr(u32 a, u32 v) { *(volatile u32 *)a = v; }
#endif

#define SPI_CTRL 0x4A0000u
#define SPI_STATUS 0x4A0004u
#define SPI_COUNT 0x4A000Cu
#define SPI_TX_DMA 0x4A0010u
#define SPI_RX_DMA 0x4A0014u
#define SPI_TX 0x4A0018u
#define SPI_RX 0x4A001Cu
#define PINMUX 0x400074u
#define DONE 0x100u
#define SPINS 200000u

#define PARAMS 0x80C800u /* in: flash address, length, destination; out: status, sum, id, ctrl, 0x4A0024 */
#define RUNNING 0x52554E21u
#define OK 1u
#define TIMEOUT 2u

#define INLINE static inline __attribute__((always_inline))

INLINE u32 wait_done(void)
{
	for (u32 i = 0; i < SPINS; i++)
		if (rd(SPI_STATUS) & DONE)
			return 1;
	return 0;
}

INLINE u32 start(u32 word, u32 bytes)
{
	wr(SPI_CTRL, rd(SPI_CTRL) | 0x22);
	for (u32 i = 0; i < bytes; i++) {
		wr(SPI_COUNT, 1);
		wr(SPI_TX, (word >> (8 * (bytes - 1 - i))) & 0xFF);
		if (!wait_done())
			return 0;
	}
	wr(SPI_CTRL, rd(SPI_CTRL) & ~2u);
	return 1;
}

INLINE u32 receive(u32 *out)
{
	wr(SPI_CTRL, rd(SPI_CTRL) | 1);
	wr(SPI_COUNT, 4);
	u32 ok = wait_done();
	*out = rd(SPI_RX);
	wr(SPI_CTRL, rd(SPI_CTRL) & ~1u);
	return ok;
}

INLINE void stop(void)
{
	wr(SPI_CTRL, rd(SPI_CTRL) & ~0x20u);
	wr(SPI_CTRL, rd(SPI_CTRL) | 2);
}

#ifndef NO_ENTRY
void flash_reader(void)
{
	u32 address = rd(PARAMS), length = rd(PARAMS + 4), out = rd(PARAMS + 8);
	u32 ctrl = rd(SPI_CTRL), mux = rd(PINMUX);
	u32 status = TIMEOUT, sum = 0, id = 0, word;

	wr(PARAMS + 12, RUNNING);
	wr(PARAMS + 24, ctrl);
	wr(PARAMS + 28, rd(0x4A0024));
	wr(SPI_CTRL, 0x1352);
	wr(SPI_TX_DMA, 0); /* the original driver leaves DMA selected after a large read */
	wr(SPI_RX_DMA, 0);
	wr(PINMUX, (mux & ~0x3300u) | 0x2200);

	if (start(0x9F, 1) && receive(&id)) {
		stop();
		if (start(0x03000000u | (address & 0xFFFFFF), 4)) {
			status = OK;
			for (u32 i = 0; i < length; i += 4) {
				if (!receive(&word)) {
					status = TIMEOUT;
					break;
				}
				wr(out + i, word);
				sum = ((sum << 1) | (sum >> 31)) + word;
			}
		}
	}
	stop();
	wr(PINMUX, mux);
	wr(SPI_CTRL, ctrl);
	wr(PARAMS + 16, sum);
	wr(PARAMS + 20, id);
	wr(PARAMS + 12, status);
}
#endif
