/* Host model of the chip's RAM and SPI flash controller, around the real RAM program. */
#include <stdlib.h>
#include <string.h>
#define HOST_TEST
#include "../tools/flash_reader.c"
unsigned char ram[0x28000], flash[0x400000];
int hang, bad_opcode;
u32 mask = 0x3FFFFF;
static u32 ctrl = 0x1352, mux = 0x4400, count, rx, op, n, addr, dma = 0x10001;
u32 rd(u32 a)
{
	if (a >= 0x800000 && a < 0x828000) { u32 v; memcpy(&v, ram + a - 0x800000, 4); return v; }
	if (a == SPI_CTRL) return ctrl;
	if (a == SPI_STATUS) return hang ? 0 : DONE;
	if (a == SPI_RX) return dma ? 0 : rx;
	if (a == PINMUX) return mux;
	if (a == 0x4A0024) return 0;
	abort();
}
void wr(u32 a, u32 v)
{
	if (a >= 0x800000 && a < 0x828000) { memcpy(ram + a - 0x800000, &v, 4); return; }
	if (a == SPI_CTRL) { if (!(v & 0x20)) n = 0; ctrl = v; }
	else if (a == SPI_TX_DMA) {}
	else if (a == SPI_RX_DMA) dma = v;
	else if (a == SPI_COUNT) {
		count = v;
		if (ctrl & 1) {
			if (op == 0x9F) rx = 0; /* the real box answers 0 here */
			else { memcpy(&rx, flash + (addr & mask), 4); addr += 4; }
		}
	} else if (a == SPI_TX) {
		if (n++ == 0) { op = v; addr = 0; if (v != 0x9F && v != 0x03) bad_opcode = 1; }
		else addr = addr << 8 | v;
	} else if (a == PINMUX) mux = v;
	else abort();
}
u32 final_ctrl(void) { return ctrl; }
u32 final_mux(void) { return mux; }
