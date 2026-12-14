import { describe, expect, it } from 'vitest';
import { portCall } from '../src/other/i18nShadow';

describe('portCall', () => {
  it('sends every option with its kind, a date by its local fields', () => {
    const call = portCall(
      'playlistsPage.createdOn',
      {
        val: new Date(2026, 11, 14, 15, 4, 5),
        count: 2,
        name: 'Ann',
        names: ['Ann', 'Bo'],
        on: true,
        none: null,
        context: undefined,
        interpolation: {},
        formatParams: { val: { year: 'numeric', month: 'long', day: 'numeric' } }
      },
      'ru'
    );
    expect(call).toEqual({
      language: 'ru',
      key: 'playlistsPage.createdOn',
      args: [
        ['val', { kind: 'date', value: [2026, 12, 14, 15, 4, 5] }],
        ['count', { kind: 'number', value: 2 }],
        ['name', { kind: 'text', value: 'Ann' }],
        ['names', { kind: 'list', value: ['Ann', 'Bo'] }],
        ['on', { kind: 'bool', value: true }],
        ['none', { kind: 'null' }],
        ['context', { kind: 'unset' }],
        ['interpolation', { kind: 'object' }]
      ],
      dateFormats: [['val', 'yearMonthDayLong']]
    });
  });

  it('does not ask for what the port does not take', () => {
    expect(portCall(['a', 'b'], {}, 'en')).toBeNull();
    expect(portCall('k', { f: () => 1 }, 'en')).toBeNull();
    expect(portCall('k', { formatParams: { val: { hour: 'numeric' } } }, 'en')).toBeNull();
    expect(portCall('k', { val: new Date(Number.NaN) }, 'en')).toBeNull();
  });
});
