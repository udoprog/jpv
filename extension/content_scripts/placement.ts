import type { Point } from './utils.js';

export interface Size {
    width: number;
    height: number;
}

export interface Placement extends Point, Size { }

/**
 * Place a popup by the text it is about, without leaving the window.
 *
 * It goes to the right of the text, below it or above it, whichever fits first.
 * If none does it goes above or below, where there is more room, and is moved
 * into the window from there, covering some of the text.
 *
 * @param rect The area the text covers.
 * @param popup The wanted size of the popup, reduced if the window is smaller.
 */
export function placePopup(
    rect: Pick<DOMRect, 'left' | 'top' | 'right' | 'bottom'>,
    popup: Size,
    margin: number,
    window: Size,
): Placement {
    let width = Math.min(popup.width, window.width);
    let height = Math.min(popup.height, window.height);

    let place = (x: number, y: number) => ({
        x: clamp(x, window.width - width, margin),
        y: clamp(y, window.height - height, margin),
        width,
        height,
    });

    if (rect.right + width + margin * 2 <= window.width) {
        return place(rect.right + margin, rect.top);
    }

    let above = rect.top;
    let below = window.height - rect.bottom;
    let needed = height + margin * 2;

    if (below >= needed || (above < needed && below >= above)) {
        return place(rect.left, rect.bottom + margin);
    }

    return place(rect.left, rect.top - height - margin);
}

/**
 * Keep a position between 0 and `max`, and `margin` away from both if there is
 * room for it.
 */
function clamp(value: number, max: number, margin: number) {
    margin = Math.max(Math.min(margin, max / 2), 0);
    return Math.min(Math.max(value, margin), max - margin);
}
