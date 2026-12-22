import assert from 'node:assert/strict';
import { test } from 'node:test';

import { placePopup } from '../content_scripts/placement.ts';

const POPUP = { width: 400, height: 600 };

function place(left: number, top: number, right: number, bottom: number, width: number, height: number) {
    return placePopup({ left, top, right, bottom }, POPUP, 10, { width, height });
}

test('beside the text when there is room', () => {
    assert.deepEqual(place(20, 50, 300, 100, 1000, 800), { x: 310, y: 50, ...POPUP });
    assert.deepEqual(place(20, 700, 300, 750, 1000, 800), { x: 310, y: 190, ...POPUP });
});

test('below or above text as wide as the window', () => {
    assert.deepEqual(place(20, 20, 680, 60, 700, 800), { x: 20, y: 70, ...POPUP });
    assert.deepEqual(place(20, 700, 680, 750, 700, 800), { x: 20, y: 90, ...POPUP });
});

test('stays in the window when it fits on no side of the text', () => {
    // More room below.
    assert.deepEqual(place(8, 3, 692, 203, 700, 800), { x: 10, y: 190, ...POPUP });
    // More room above.
    assert.deepEqual(place(8, 400, 692, 700, 700, 800), { x: 10, y: 10, ...POPUP });
    // The text covers more than the window.
    assert.deepEqual(place(8, -500, 692, 1500, 700, 800), { x: 10, y: 10, ...POPUP });
});

test('shrinks to a window smaller than the popup', () => {
    assert.deepEqual(place(8, 8, 292, 60, 300, 400), { x: 0, y: 0, width: 300, height: 400 });
});
