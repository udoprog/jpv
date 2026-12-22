import assert from 'node:assert/strict';
import { test } from 'node:test';
import { JSDOM } from 'jsdom';

import { findBoundaries, findText, getBoundingElement } from '../content_scripts/text.ts';
import type { Position } from '../content_scripts/text.ts';

/**
 * Point at the first occurrence of `target` in the page, and find its sentence.
 *
 * There is no layout, so text is pointed at when it includes the first
 * character of the target.
 */
function hover(html: string, target: string) {
    let { document } = new JSDOM(`<!doctype html><body>${html}</body>`).window;
    let walker = document.createTreeWalker(document.body, 4);

    while (walker.nextNode()) {
        let node = walker.currentNode as Text;
        let offset = node.data.indexOf(target);

        if (offset === -1) {
            continue;
        }

        let range = document.createRange();

        let isOver = (start: Position, end: Position) => {
            range.setStart(start.node, start.offset);
            range.setEnd(end.node, end.offset);
            return range.comparePoint(node, offset) === 0 && range.comparePoint(node, offset + 1) === 0;
        };

        let element = getBoundingElement(node.parentElement!);
        assert.ok(element);
        let found = findText(element, isOver);
        return found && { text: found.text, pointOver: found.pointOver };
    }

    throw new Error(`no text ${target}`);
}

test('text after a nested element is found', () => {
    let html = '<p>私は<b>日本語</b>を<i><u>毎日</u></i>勉強する</p>';
    let text = '私は日本語を毎日勉強する';

    for (let c of ['私', '日本', '本', 'を', '毎', '勉', 'る']) {
        assert.deepEqual(hover(html, c), { text, pointOver: text.indexOf(c) });
    }
});

test('sentences are split across nested elements', () => {
    let html = '<p>最初の文。<a>リンク</a>最後の言葉です。<b>次</b>の文。</p>';

    assert.deepEqual(hover(html, '初'), { text: '最初の文。', pointOver: 1 });
    assert.deepEqual(hover(html, 'ン'), { text: 'リンク最後の言葉です。', pointOver: 1 });
    assert.deepEqual(hover(html, '言'), { text: 'リンク最後の言葉です。', pointOver: 6 });
    assert.deepEqual(hover(html, '次'), { text: '次の文。', pointOver: 0 });
});

test('furigana is left out of the sentence', () => {
    let html = '<p>昨日<ruby>学校<rp>(</rp><rt>がっこう</rt><rp>)</rp></ruby>へ行きました。</p>';
    let text = '昨日学校へ行きました。';

    assert.deepEqual(hover(html, '昨'), { text, pointOver: 0 });
    assert.deepEqual(hover(html, '校'), { text, pointOver: 3 });
    assert.deepEqual(hover(html, '行'), { text, pointOver: 5 });
});

test('characters outside of the BMP count as one', () => {
    assert.deepEqual(hover('<p>😀😀食べる</p>', '食'), { text: '😀😀食べる', pointOver: 2 });
    assert.deepEqual(hover('<p>𠮟<b>られる</b></p>', 'ら'), { text: '𠮟られる', pointOver: 1 });
});

test('blanks around a sentence are not counted', () => {
    assert.deepEqual(hover('<p>\n  食べる。\n  飲む\n</p>', 'べ'), { text: '食べる。', pointOver: 1 });
    assert.deepEqual(hover('<p>\n  食べる。\n  飲む\n</p>', '飲'), { text: '飲む', pointOver: 0 });
    assert.deepEqual(hover('<p>「はい」 と言った</p>', '言'), { text: 'と言った', pointOver: 1 });
});

test('text after a quote is counted from its end', () => {
    assert.deepEqual(hover('<p>彼は「はい」と言った。</p>', 'は'), { text: '彼は', pointOver: 1 });
    assert.deepEqual(hover('<p>彼は「はい」と言った。</p>', 'い'), { text: '「はい」', pointOver: 2 });
    assert.deepEqual(hover('<p>彼は「はい」と言った。</p>', '言'), { text: 'と言った。', pointOver: 1 });
});

test('a sentence can be pointed at between its characters', () => {
    let { document } = new JSDOM('<p>一。<b>二</b>三。四。</p>').window;
    let p = document.querySelector('p')!;
    let range = document.createRange();

    // Between 二 and 三.
    let isOver = (start: Position, end: Position) => {
        range.setStart(start.node, start.offset);
        range.setEnd(end.node, end.offset);
        return range.toString().includes('二三');
    };

    let found = findText(p, isOver);
    assert.equal(found?.text, '二三。');
    assert.equal(found?.pointOver, null);
    assert.equal(findText(p, () => false), null);
});

test('a quote which is never closed does not hide what follows', () => {
    assert.deepEqual(findBoundaries([...'3 < 5。次。']), [6, 8]);
    assert.deepEqual(findBoundaries([...'一。「二。」三']), [2, 2, 6]);
});

test('ruby is part of the element around it', () => {
    let { document } = new JSDOM('<p>昨日<b><ruby>学校<rt>がっこう</rt></ruby></b></p>').window;
    let p = document.querySelector('p')!;

    assert.equal(getBoundingElement(document.querySelector('ruby')!), p);
    assert.equal(getBoundingElement(p), p);
    assert.equal(getBoundingElement(document.body), null);
});
