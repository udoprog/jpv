/**
 * A position in a text node, in UTF-16 units as the DOM counts them.
 */
export interface Position {
    node: Text;
    offset: number;
}

/**
 * Test if the text between two positions is under the pointer.
 */
export type IsOver = (start: Position, end: Position) => boolean;

export interface FoundText {
    text: string;
    /**
     * The character in `text` which is pointed at, in code points.
     */
    pointOver: number | null;
    start: Position;
    end: Position;
}

interface Char {
    c: string;
    start: Position;
    end: Position;
}

/**
 * Elements whose text is not part of the sentence they are in.
 */
const SKIPPED = ['rt', 'rp', 'rtc', 'script', 'style'];

const INLINE = ['inline', 'inline-block', 'ruby', 'ruby-base'];

/**
 * Find the sentence which is pointed at in the given element.
 *
 * @returns The sentence, or null if there is none under the pointer.
 */
export function findText(root: Element, isOver: IsOver): FoundText | null {
    let { chars, pointOver } = collect(root, isOver);

    if (chars.length === 0) {
        return null;
    }

    let bounds = findBoundaries(chars.map(({ c }) => c));
    let start = 0;
    let end = chars.length;

    if (pointOver !== null) {
        for (let bound of bounds) {
            if (bound > pointOver) {
                end = bound;
                break;
            }

            start = bound;
        }
    } else if (bounds.length > 0) {
        // The pointer is between characters, so narrow the text for as long as
        // the area it covers is still pointed at.
        let isOverChars = (start: number, end: number) =>
            start < end && isOver(chars[start].start, chars[end - 1].end);

        if (!isOverChars(start, end)) {
            return null;
        }

        for (let bound of bounds) {
            if (!isOverChars(bound, end)) {
                break;
            }

            start = bound;
        }

        for (let bound of bounds.reverse()) {
            if (!isOverChars(start, bound)) {
                break;
            }

            end = bound;
        }
    }

    while (start < end && isBlank(chars[start].c)) {
        start += 1;
    }

    while (start < end && isBlank(chars[end - 1].c)) {
        end -= 1;
    }

    if (start === end) {
        return null;
    }

    if (pointOver !== null) {
        // Blanks around the sentence are not part of it.
        pointOver = pointOver >= start && pointOver < end ? pointOver - start : null;
    }

    return {
        text: chars.slice(start, end).map(({ c }) => c).join(''),
        pointOver,
        start: chars[start].start,
        end: chars[end - 1].end,
    };
}

/**
 * Collect the characters of an element in document order, and which one of them
 * is pointed at.
 */
function collect(root: Element, isOver: IsOver): { chars: Char[], pointOver: number | null } {
    let chars: Char[] = [];
    let pointOver: number | null = null;

    // SHOW_ELEMENT | SHOW_TEXT
    let walker = root.ownerDocument.createTreeWalker(root, 0x1 | 0x4, (node) => {
        if (isText(node)) {
            return 1; // FILTER_ACCEPT
        }

        // FILTER_REJECT leaves out everything in the element, FILTER_SKIP only
        // the element itself.
        return SKIPPED.includes((node as Element).localName) ? 2 : 3;
    });

    while (walker.nextNode()) {
        let node = walker.currentNode as Text;
        let offset = 0;

        // Measuring every character is slow, so only do it where it matters.
        let isNodeOver = isOver({ node, offset: 0 }, { node, offset: node.data.length });

        for (let c of node.data) {
            let start = { node, offset };
            offset += c.length;
            let end = { node, offset };

            if (isNodeOver && isOver(start, end)) {
                pointOver = chars.length;
            }

            chars.push({ c, start, end });
        }
    }

    return { chars, pointOver };
}

/**
 * Find the indexes at which a sentence or a quote starts or ends, in order.
 */
export function findBoundaries(chars: string[]): number[] {
    let output: number[] = [];
    let leading = true;
    let i = 0;

    while (i < chars.length) {
        if (isWhiteSpace(chars[i])) {
            while (i < chars.length && isWhiteSpace(chars[i])) {
                i += 1;
            }

            if (i === chars.length) {
                break;
            }

            if (leading) {
                output.push(i);
            }
        }

        leading = false;

        let closing = closingQuote(chars[i]);
        let close = closing !== null ? chars.indexOf(closing, i + 1) : -1;

        if (close !== -1) {
            output.push(i, close + 1);
            i = close + 1;
            continue;
        }

        if (isPunctuation(chars[i])) {
            while (i < chars.length && isPunctuationOrNumerical(chars[i])) {
                i += 1;
            }

            output.push(i);
            leading = true;
            continue;
        }

        i += 1;
    }

    return output;
}

/**
 * Find the element whose text a sentence in the given element is part of.
 *
 * @returns The bounding element or null if it contains no text.
 */
export function getBoundingElement(el: Element): Element | null {
    if (!el.textContent || el.localName === 'body') {
        return null;
    }

    let current = el;

    while (isInlineElement(current) && current.parentElement) {
        current = current.parentElement;
    }

    return current;
}

function isInlineElement(el: Element): boolean {
    let style = el.ownerDocument.defaultView?.getComputedStyle(el);
    return style !== undefined && INLINE.includes(style.display);
}

function isText(node: Node): node is Text {
    return node.nodeType === 3;
}

function closingQuote(c: string): string | null {
    switch (c) {
        case '「':
            return '」';
        case '"':
            return '"';
        case '“':
            return '”';
        case '(':
            return ')';
        case '[':
            return ']';
        case '{':
            return '}';
        case '<':
            return '>';
        default:
            return null;
    }
}

function isBlank(c: string): boolean {
    return c.trim() === '';
}

function isWhiteSpace(c: string): boolean {
    return c === ' ' || c === '　' || c === '\n' || c === '\t';
}

function isPunctuation(c: string): boolean {
    return c === '.' || c === '。' || c === '!' || c === '！' || c === '?' || c === '？';
}

function isNumerical(c: string): boolean {
    return c >= '0' && c <= '9';
}

function isPunctuationOrNumerical(c: string): boolean {
    return isPunctuation(c) || isNumerical(c);
}
