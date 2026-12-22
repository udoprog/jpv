import assert from 'node:assert/strict';
import { test } from 'node:test';

import { installChrome, installPage, settle } from './browser.ts';

const { stored } = installChrome({}, [{ id: 1, url: 'file:///home/a.html' }]);
const window = await installPage('pages/popup.html');

globalThis.fetch = async () => {
    throw new TypeError('Failed to fetch');
};

await import('../pages/popup.ts');
window.dispatchEvent(new window.Event('load'));
await settle();

function element(id: string): HTMLInputElement {
    return window.document.getElementById(id) as HTMLInputElement;
}

test('local files can be toggled while the service is stopped', async () => {
    assert.equal(element('domain').textContent, 'local files');
    assert.equal(element('status').textContent, 'enabled');
    assert.ok(element('unavailable').classList.contains('active'));

    element('select').click();
    await settle();
    assert.deepEqual(stored, { 'domain/': { select: false } });

    element('power').click();
    await settle();
    assert.equal(element('status').textContent, 'disabled');
    assert.ok(element('select').disabled);
    assert.deepEqual(stored, { 'domain/': { enabled: false, select: false } });
});
