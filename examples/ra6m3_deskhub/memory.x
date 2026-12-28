/* Renesas R7FA6M3AH3CFB (2 MB Flash, 640 KB SRAM)
 *
 * SAFETY:
 *   _stext = ORIGIN(FLASH) + 0x500 reserves Option-Setting Memory (0x0400..0x04FF) as 0xFF.
 *   VRAM (0x1FFE0000, 256K) holds the second 480x272 RGB565 framebuffer (~255 KB).
 *   RAM  (0x20020000, 384K) stays strictly inside 0x20000000..0x20080000 for probe-rs RTT.
 */
MEMORY
{
  FLASH : ORIGIN = 0x00000000, LENGTH = 2048K
  VRAM  : ORIGIN = 0x1FFE0000, LENGTH = 256K
  RAM   : ORIGIN = 0x20020000, LENGTH = 384K
}

_stext = ORIGIN(FLASH) + 0x500;
