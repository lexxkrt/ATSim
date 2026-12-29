/*
 * ATtiny13: мигание светодиодом на PB0 по прерыванию переполнения Timer0.
 * Тактовая частота: 1.2 МГц (внутренний генератор 9.6 МГц / 8).
 * Схема: PB0 -> анод светодиода (катод на GND).
 */
#define F_CPU 1200000UL
#include <avr/io.h>
#include <avr/interrupt.h>

ISR(TIM0_OVF_vect)
{
    PORTB ^= (1 << PB0);
}

int main(void)
{
    DDRB |= (1 << PB0);
    PORTB &= ~(1 << PB0);

    TCCR0A = 0;
    TCCR0B = (1 << CS02) | (1 << CS00); /* clk/1024: переполнение ~213 мс */
    TIMSK0 = (1 << TOIE0);
    sei();

    for (;;) {
        /* основной цикл свободен: вся работа в прерывании */
    }
}
