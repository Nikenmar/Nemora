import { describe, expect, it } from 'vitest';
import { valueRounder } from '../src/utils/valueRounder';

describe('compact statistics', () => {
  it('keeps small counts numeric', () => {
    expect(valueRounder(359)).toBe(359);
  });

  it.each([
    [1_000, '1\u202fK'],
    [1_710, '1.71\u202fK'],
    [1_694, '1.69\u202fK'],
    [1_000_000, '1\u202fM'],
    [1_000_000_000, '1\u202fB'],
    [1_000_000_000_000, '1\u202fT']
  ])('keeps the suffix attached to %i with a narrow nonbreaking space', (count, expected) => {
    expect(valueRounder(count)).toBe(expected);
  });
});
