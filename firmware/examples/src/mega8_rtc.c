/*
 * ATmega8: часы реального времени на DS1307 (аппаратный TWI) + вывод на TM1637 и UART.
 *   PC4 (SDA, вывод 27) - DS1307, линия SDA (подтяжка на модуле)
 *   PC5 (SCL, вывод 28) - DS1307, линия SCL (подтяжка на модуле)
 *   PB0                 - TM1637, CLK
 *   PB1                 - TM1637, DIO
 *   PD3                 - светодиод (мигает раз в секунду)
 *   PD1 (TXD)           - UART 9600 8N1, строка "RTC HH:MM:SS DD.MM.YYYY"
 *
 * Если при старте у DS1307 установлен бит CH (часы остановлены), прошивка
 * записывает начальное время 12:34:56 27.12.2026 (воскресенье) и запускает часы.
 * Затем каждую секунду читает время по TWI (повторный START), показывает часы и
 * минуты на TM1637 и печатает полную дату и время в UART.
 *
 * Тактовая частота: 8 МГц.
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

static void uart_put2(uint8_t v)
{
    uart_putc('0' + (char)((v / 10) % 10));
    uart_putc('0' + (char)(v % 10));
}

static void delay_ms(uint16_t ms)
{
    while (ms--) {
        _delay_ms(1);
    }
}

/* ---------------- Аппаратный TWI (ATmega8: PC4 = SDA, PC5 = SCL) ---------------- */
#define TWI_START 0x08
#define TWI_RESTART 0x10
#define TWI_MT_SLA_ACK 0x18
#define TWI_MT_DATA_ACK 0x28
#define TWI_MR_SLA_ACK 0x40
#define TWI_MR_DATA_ACK 0x50
#define TWI_MR_DATA_NACK 0x58

static void twi_init(void)
{
    TWSR = 0;  /* предделитель 1 */
    TWBR = 32; /* 100 кГц при 8 МГц: 8e6 / (16 + 2*32) */
    TWCR = (1 << TWEN);
}

static uint8_t twi_start(void)
{
    TWCR = (1 << TWINT) | (1 << TWSTA) | (1 << TWEN);
    while (!(TWCR & (1 << TWINT))) {
    }
    return TWSR & 0xF8;
}

static void twi_stop(void)
{
    TWCR = (1 << TWINT) | (1 << TWSTO) | (1 << TWEN);
    /* после STOP флаг TWINT не устанавливается — просто даём шине освободиться */
    _delay_us(10);
}

static uint8_t twi_write(uint8_t data)
{
    TWDR = data;
    TWCR = (1 << TWINT) | (1 << TWEN);
    while (!(TWCR & (1 << TWINT))) {
    }
    return TWSR & 0xF8;
}

static uint8_t twi_read(uint8_t ack)
{
    TWCR = (1 << TWINT) | (1 << TWEN) | (ack ? (1 << TWEA) : 0);
    while (!(TWCR & (1 << TWINT))) {
    }
    return TWDR;
}

/* ---------------- DS1307 (адрес 0x68) ---------------- */
#define RTC_ADDR_W 0xD0
#define RTC_ADDR_R 0xD1

static void rtc_write(uint8_t reg, const uint8_t *data, uint8_t len)
{
    twi_start();
    twi_write(RTC_ADDR_W);
    twi_write(reg);
    for (uint8_t i = 0; i < len; i++) {
        twi_write(data[i]);
    }
    twi_stop();
}

static void rtc_read(uint8_t reg, uint8_t *data, uint8_t len)
{
    twi_start();
    twi_write(RTC_ADDR_W);
    twi_write(reg);
    twi_start(); /* повторный START: переключаемся на чтение с того же указателя */
    twi_write(RTC_ADDR_R);
    for (uint8_t i = 0; i < len; i++) {
        data[i] = twi_read(i + 1 < len);
    }
    twi_stop();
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

static void tm_show(const uint8_t seg[4])
{
    tm_start();
    tm_write(0x40); /* автоинкремент адреса */
    tm_stop();
    tm_start();
    tm_write(0xC0);
    for (uint8_t i = 0; i < 4; i++) {
        tm_write(seg[i]);
    }
    tm_stop();
    tm_start();
    tm_write(0x8F); /* вкл, яркость 7/8 */
    tm_stop();
}

/* ---------------- main ---------------- */
int main(void)
{
    uint8_t led = 0;

    TM_DDR |= TM_CLK | TM_DIO;
    TM_PORT |= TM_CLK | TM_DIO;

    DDRD |= (1 << PD3);
    PORTD &= ~(1 << PD3);
    DDRC &= ~((1 << PC4) | (1 << PC5)); /* SDA/SCL — входы (TWI) */

    uart_init();
    twi_init();
    uart_puts("ATSim demo: ATmega8 + DS1307 (TWI) + TM1637\r\n");

    /* Если генератор DS1307 остановлен (CH=1) — записываем время и запускаем часы. */
    uint8_t sec = 0;
    rtc_read(0x00, &sec, 1);
    if (sec & 0x80) {
        const uint8_t init[7] = {
            0x56, /* сек = 56, CH = 0 — осциллятор запущен */
            0x34, /* мин = 34 */
            0x12, /* часы = 12, 24-часовой режим */
            0x07, /* день недели = 7 (воскресенье) */
            0x27, /* число = 27 */
            0x12, /* месяц = 12 */
            0x26  /* год = 2026 */
        };
        rtc_write(0x00, init, sizeof(init));
        uart_puts("RTC set: 12:34:56 27.12.2026\r\n");
    }

    for (;;) {
        uint8_t t[7];
        uint8_t seg[4];
        uint8_t ss, mm, hh, dd, mo, yy;

        rtc_read(0x00, t, 7);
        ss = (uint8_t)((t[0] & 0x0F) + ((t[0] >> 4) & 0x07) * 10);
        mm = (uint8_t)((t[1] & 0x0F) + ((t[1] >> 4) & 0x07) * 10);
        hh = (uint8_t)((t[2] & 0x0F) + ((t[2] >> 4) & 0x03) * 10);
        dd = (uint8_t)((t[4] & 0x0F) + ((t[4] >> 4) & 0x03) * 10);
        mo = (uint8_t)((t[5] & 0x0F) + ((t[5] >> 4) & 0x01) * 10);
        yy = (uint8_t)((t[6] & 0x0F) + ((t[6] >> 4) & 0x0F) * 10);

        /* На TM1637 — часы и минуты с двоеточием: "12:34" */
        seg[0] = SEG_DIG[hh / 10];
        seg[1] = SEG_DIG[hh % 10] | 0x80;
        seg[2] = SEG_DIG[mm / 10];
        seg[3] = SEG_DIG[mm % 10];
        tm_show(seg);

        /* В UART — полные дата и время */
        uart_puts("RTC ");
        uart_put2(hh);
        uart_putc(':');
        uart_put2(mm);
        uart_putc(':');
        uart_put2(ss);
        uart_putc(' ');
        uart_put2(dd);
        uart_putc('.');
        uart_put2(mo);
        uart_putc('.');
        uart_puts("20");
        uart_put2(yy);
        uart_puts("\r\n");

        /* Светодиод мигает раз в секунду */
        led ^= 1;
        if (led) {
            PORTD |= (1 << PD3);
        } else {
            PORTD &= ~(1 << PD3);
        }

        delay_ms(1000);
    }
}
