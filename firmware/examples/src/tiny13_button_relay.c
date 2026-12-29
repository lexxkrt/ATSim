/*
 * ATtiny13: кнопка на PB1 (замыкает на GND), светодиод на PB0, реле на PB2.
 * Каждое нажатие кнопки переключает реле и светодиод.
 * Тактовая частота: 1.2 МГц.
 */
#define F_CPU 1200000UL
#include <avr/io.h>
#include <util/delay.h>

int main(void)
{
    DDRB |= (1 << PB0) | (1 << PB2);   /* LED, реле */
    DDRB &= ~(1 << PB1);               /* кнопка - вход */
    PORTB |= (1 << PB1);               /* внутренняя подтяжка */
    PORTB &= ~((1 << PB0) | (1 << PB2));

    unsigned char relay = 0;

    for (;;) {
        if (!(PINB & (1 << PB1))) {
            _delay_ms(25);             /* подавление дребезга */
            if (!(PINB & (1 << PB1))) {
                relay ^= 1;
                if (relay) {
                    PORTB |= (1 << PB0) | (1 << PB2);
                } else {
                    PORTB &= ~((1 << PB0) | (1 << PB2));
                }
                while (!(PINB & (1 << PB1))) {
                    /* ждём отпускания */
                }
                _delay_ms(25);
            }
        }
    }
}
