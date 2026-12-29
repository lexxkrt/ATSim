/*
 * ATmega8: цифровой термометр.
 *   PD2 (INT0)  - DS18B20, линия DQ (на модуле есть подтяжка 4.7 кОм)
 *   PB0         - TM1637, CLK
 *   PB1         - TM1637, DIO
 *   PD3         - светодиод (мигает раз в цикл)
 *   PD4         - реле (включается при T >= порога, по умолчанию 26.0 C)
 *   PD1 (TXD)   - UART 9600 8N1, вывод температуры и состояния реле
 *   PD0 (RXD)   - UART 9600 8N1, команды '+' / '-' меняют порог на 1 C
 *
 * Тактовая частота: 8 МГц (внешний кварц / внутренний RC).
 */
#define F_CPU 8000000UL
#include <avr/io.h>
#include <util/delay.h>

/* ---------------- UART ---------------- */
static void uart_init(void)
{
    UBRRL = 51; /* 9600 бод при 8 МГц */
    UCSRB = (1 << TXEN) | (1 << RXEN);
    UCSRC = (1 << URSEL) | (1 << UCSZ1) | (1 << UCSZ0); /* 8N1 */
}

static void uart_putc(char c)
{
    while (!(UCSRA & (1 << UDRE))) {
    }
    UDR = c;
}

static void uart_puts(const char *s)
{
    while (*s) {
        uart_putc(*s++);
    }
}

/* Печать значения в десятых долях: 254 -> "25.4", -52 -> "-5.2" */
static void uart_put_t10(int16_t v)
{
    uint16_t a;
    if (v < 0) {
        uart_putc('-');
        a = (uint16_t)(-v);
    } else {
        a = (uint16_t)v;
    }
    uint16_t ip = a / 10;
    if (ip >= 10) {
        uart_putc('0' + (char)(ip / 10));
    }
    uart_putc('0' + (char)(ip % 10));
    uart_putc('.');
    uart_putc('0' + (char)(a % 10));
}

/* ---------------- задержка ---------------- */
static void delay_ms(uint16_t ms)
{
    while (ms--) {
        _delay_ms(1);
    }
}

/* ---------------- 1-Wire (DS18B20) ---------------- */
#define OW_DDR DDRD
#define OW_PORT PORTD
#define OW_PIN PIND
#define OW_MASK (1 << PD2)

static void ow_low(void)
{
    OW_PORT &= ~OW_MASK;
    OW_DDR |= OW_MASK;
}

static void ow_release(void)
{
    OW_DDR &= ~OW_MASK;
}

static uint8_t ow_reset(void)
{
    ow_low();
    _delay_us(480);
    ow_release();
    _delay_us(70);
    uint8_t present = !(OW_PIN & OW_MASK);
    _delay_us(410);
    return present;
}

static void ow_write_bit(uint8_t b)
{
    ow_low();
    if (b) {
        _delay_us(6);
        ow_release();
        _delay_us(64);
    } else {
        _delay_us(60);
        ow_release();
        _delay_us(10);
    }
}

static uint8_t ow_read_bit(void)
{
    uint8_t v;
    ow_low();
    _delay_us(3);
    ow_release();
    _delay_us(10);
    v = (OW_PIN & OW_MASK) ? 1 : 0;
    _delay_us(53);
    return v;
}

static void ow_write_byte(uint8_t v)
{
    for (uint8_t i = 0; i < 8; i++) {
        ow_write_bit(v & 1);
        v >>= 1;
    }
}

static uint8_t ow_read_byte(void)
{
    uint8_t v = 0;
    for (uint8_t i = 0; i < 8; i++) {
        v >>= 1;
        if (ow_read_bit()) {
            v |= 0x80;
        }
    }
    return v;
}

static uint8_t ow_crc8(const uint8_t *data, uint8_t len)
{
    uint8_t crc = 0;
    for (uint8_t i = 0; i < len; i++) {
        uint8_t in = data[i];
        for (uint8_t b = 0; b < 8; b++) {
            uint8_t mix = (crc ^ in) & 1;
            crc >>= 1;
            if (mix) {
                crc ^= 0x8C;
            }
            in >>= 1;
        }
    }
    return crc;
}

/* Возвращает сырое значение (1/16 C) или ok=0 при ошибке. */
static int16_t ds_read_temp(uint8_t *ok)
{
    uint8_t sp[9];
    *ok = 0;
    if (!ow_reset()) {
        return 0;
    }
    ow_write_byte(0xCC); /* Skip ROM */
    ow_write_byte(0x44); /* Convert T */
    delay_ms(750);
    if (!ow_reset()) {
        return 0;
    }
    ow_write_byte(0xCC); /* Skip ROM */
    ow_write_byte(0xBE); /* Read Scratchpad */
    for (uint8_t i = 0; i < 9; i++) {
        sp[i] = ow_read_byte();
    }
    if (ow_crc8(sp, 8) != sp[8]) {
        return 0;
    }
    *ok = 1;
    return (int16_t)(((uint16_t)sp[1] << 8) | sp[0]);
}

/* ---------------- TM1637 ---------------- */
#define TM_DDR DDRB
#define TM_PORT PORTB
#define TM_PIN PINB
#define TM_CLK (1 << PB0)
#define TM_DIO (1 << PB1)

static inline void clk_hi(void) { TM_PORT |= TM_CLK; }
static inline void clk_lo(void) { TM_PORT &= ~TM_CLK; }
static inline void dio_hi(void) { TM_DDR |= TM_DIO; TM_PORT |= TM_DIO; }
static inline void dio_lo(void) { TM_DDR |= TM_DIO; TM_PORT &= ~TM_DIO; }
static inline void dio_in(void) { TM_DDR &= ~TM_DIO; }

static void tm_start(void)
{
    dio_hi();
    clk_hi();
    _delay_us(5);
    dio_lo();
    _delay_us(5);
    clk_lo();
    _delay_us(5);
}

static void tm_stop(void)
{
    clk_lo();
    _delay_us(5);
    dio_lo();
    _delay_us(5);
    clk_hi();
    _delay_us(5);
    dio_hi();
    _delay_us(5);
}

static uint8_t tm_write(uint8_t b)
{
    uint8_t ack;
    for (uint8_t i = 0; i < 8; i++) {
        clk_lo();
        _delay_us(5);
        if (b & 1) {
            dio_hi();
        } else {
            dio_lo();
        }
        _delay_us(5);
        clk_hi();
        _delay_us(5);
        b >>= 1;
    }
    /* девятый такт: отпускаем DIO и читаем ACK */
    clk_lo();
    dio_in();
    _delay_us(5);
    clk_hi();
    _delay_us(5);
    ack = (TM_PIN & TM_DIO) ? 0 : 1;
    clk_lo();
    _delay_us(5);
    dio_hi();
    _delay_us(5);
    return ack;
}

static const uint8_t SEG_DIG[10] = {
    0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F
};
#define SEG_MINUS 0x40
#define SEG_C 0x39

static void tm_show(const uint8_t seg[4])
{
    /* команда данных: автоинкремент адреса */
    tm_start();
    tm_write(0x40);
    tm_stop();
    /* адрес 0xC0 и 4 байта знакомест */
    tm_start();
    tm_write(0xC0);
    for (uint8_t i = 0; i < 4; i++) {
        tm_write(seg[i]);
    }
    tm_stop();
    /* управление дисплеем: вкл, яркость 7/8 */
    tm_start();
    tm_write(0x8F);
    tm_stop();
}

static void tm_show_temp(uint8_t ok, int32_t t10)
{
    uint8_t seg[4];
    if (!ok) {
        seg[0] = 0x79; /* E */
        seg[1] = 0x50; /* r */
        seg[2] = 0x50; /* r */
        seg[3] = SEG_C;
    } else if (t10 < 0 && t10 > -1000) {
        uint16_t a = (uint16_t)(-t10);
        if (a <= 99) {
            /* -9.9 .. -0.1 */
            seg[0] = SEG_MINUS;
            seg[1] = SEG_DIG[(a / 10) % 10] | 0x80;
            seg[2] = SEG_DIG[a % 10];
            seg[3] = SEG_C;
        } else {
            /* -99.9 .. -10.0: без буквы C */
            seg[0] = SEG_MINUS;
            seg[1] = SEG_DIG[(a / 100) % 10];
            seg[2] = SEG_DIG[(a / 10) % 10] | 0x80;
            seg[3] = SEG_DIG[a % 10];
        }
    } else if (t10 >= 0 && t10 <= 999) {
        /* 0.0 .. 99.9 */
        uint16_t a = (uint16_t)t10;
        seg[0] = SEG_DIG[(a / 100) % 10];
        seg[1] = SEG_DIG[(a / 10) % 10] | 0x80;
        seg[2] = SEG_DIG[a % 10];
        seg[3] = SEG_C;
    } else if (t10 > 999 && t10 <= 9999) {
        /* 100.0 .. 999.9 -> целые градусы */
        uint16_t v = (uint16_t)(t10 / 10);
        seg[0] = SEG_DIG[(v / 100) % 10];
        seg[1] = SEG_DIG[(v / 10) % 10];
        seg[2] = SEG_DIG[v % 10];
        seg[3] = SEG_C;
    } else {
        seg[0] = 0x79;
        seg[1] = 0x50;
        seg[2] = 0x50;
        seg[3] = SEG_C;
    }
    tm_show(seg);
}

/* ---------------- main ---------------- */
int main(void)
{
    uint8_t led = 0;
    int16_t limit10 = 260; /* порог включения реле, 26.0 C */

    TM_DDR |= TM_CLK | TM_DIO;
    TM_PORT |= TM_CLK | TM_DIO; /* шина TM1637 в состоянии покоя = 1 */

    DDRD |= (1 << PD3) | (1 << PD4); /* LED, реле */
    PORTD &= ~((1 << PD3) | (1 << PD4));
    DDRD &= ~OW_MASK; /* DQ - вход, подтяжка на модуле датчика */

    uart_init();
    uart_puts("ATSim demo: ATmega8 + DS18B20 + TM1637\r\n");

    for (;;) {
        uint8_t ok;
        int16_t raw = ds_read_temp(&ok);
        int32_t t10 = 0;
        if (ok) {
            t10 = ((int32_t)raw * 10) / 16;
        }

        tm_show_temp(ok, t10);

        if (ok && t10 >= limit10) {
            PORTD |= (1 << PD4);
        } else {
            PORTD &= ~(1 << PD4);
        }

        led ^= 1;
        if (led) {
            PORTD |= (1 << PD3);
        } else {
            PORTD &= ~(1 << PD3);
        }

        uart_puts("T=");
        if (ok) {
            uart_put_t10((int16_t)t10);
        } else {
            uart_puts("--");
        }
        uart_puts("C relay=");
        uart_puts((ok && t10 >= limit10) ? "ON" : "OFF");
        uart_puts(" limit=");
        uart_put_t10(limit10);
        uart_puts("C\r\n");

        /* команды из консоли: '+' / '-' меняют порог на 1 C */
        while (UCSRA & (1 << RXC)) {
            char c = UDR;
            if (c == '+') {
                limit10 += 10;
            } else if (c == '-') {
                limit10 -= 10;
            }
            if (limit10 < 0) {
                limit10 = 0;
            }
            if (limit10 > 990) {
                limit10 = 990;
            }
        }
    }
}
