/*
 * ATtiny2313: мигание светодиодом на PB0 по прерыванию Timer0 и вывод в USART.
 * Тактовая частота: 8 МГц. USART: 9600 бод, 8N1, TXD — PD1 (вывод 3), RXD — PD0 (вывод 2).
 * Схема: PB0 (вывод 12) -> анод светодиода, катод -> GND (вывод 10).
 * Раз в ~0,52 с (16 переполнений Timer0 при clk/1024) прошивка переключает
 * светодиод и печатает строку "ATSim ATtiny2313: tick N"; принятые по USART
 * байты возвращает эхом.
 */
#define F_CPU 8000000UL
#define BAUD 9600UL

#include <avr/io.h>
#include <avr/interrupt.h>

static volatile uint8_t t0_overflows;
static volatile uint8_t report_pending;
static uint16_t tick_no;

ISR(TIMER0_OVF_vect)
{
    t0_overflows++;
    if (t0_overflows >= 16) {
        t0_overflows = 0;
        report_pending++;
        PORTB ^= (1 << PB0);
    }
}

static void uart_init(void)
{
    uint16_t ubrr = (uint16_t)(F_CPU / (16UL * BAUD) - 1);
    UBRRH = (uint8_t)(ubrr >> 8);
    UBRRL = (uint8_t)ubrr;
    UCSRC = (1 << UCSZ1) | (1 << UCSZ0); /* 8 бит данных, без чётности, 1 стоп-бит */
    UCSRB = (1 << TXEN) | (1 << RXEN);
    UCSRA = 0;
}

static void uart_putc(uint8_t c)
{
    while (!(UCSRA & (1 << UDRE)))
        ;
    UDR = c;
}

static void uart_puts(const char *s)
{
    while (*s)
        uart_putc((uint8_t)*s++);
}

static void uart_putu(uint16_t v)
{
    char buf[6];
    uint8_t i = 0;
    if (v == 0) {
        uart_putc('0');
        return;
    }
    while (v > 0) {
        buf[i++] = (char)('0' + v % 10);
        v /= 10;
    }
    while (i > 0)
        uart_putc((uint8_t)buf[--i]);
}

int main(void)
{
    DDRB |= (1 << PB0);
    PORTB &= ~(1 << PB0);

    uart_init();

    TCCR0A = 0;
    TCCR0B = (1 << CS02) | (1 << CS00); /* clk/1024: переполнение каждые ~32,8 мс */
    TIMSK = (1 << TOIE0);
    sei();

    for (;;) {
        if (report_pending) {
            report_pending--;
            tick_no++;
            uart_puts("ATSim ATtiny2313: tick ");
            uart_putu(tick_no);
            uart_puts("\r\n");
        }
        if (UCSRA & (1 << RXC)) {
            uint8_t c = UDR; /* эхо принятого байта */
            uart_putc(c);
        }
    }
}
