import assert from 'node:assert/strict';
import { test } from 'node:test';

import { installChrome, installPage, settle } from './browser.ts';

const { stored } = installChrome({ settings: { port: 5000, width: 500 } });
const window = await installPage('pages/options.html');
await import('../pages/options.ts');
await settle();

function input(id: string): HTMLInputElement {
    return window.document.getElementById(id) as HTMLInputElement;
}

async function enter(id: string, value: string) {
    input(id).value = value;
    input(id).dispatchEvent(new window.Event('change'));
    await settle();
}

test('invalid input keeps the last valid value', async () => {
    for (let value of ['', 'abc', '-1', '65536']) {
        await enter('port', value);
        assert.equal(input('port').value, '5000', value);
    }

    await enter('width', '-5');
    assert.equal(input('width').value, '500');
    assert.deepEqual(stored.settings, { port: 5000, width: 500 });
});

test('values from before a reset stay gone', async () => {
    input('reset').click();
    await settle();
    assert.deepEqual(stored.settings, {});
    assert.equal(input('port').value, '44714');
    assert.ok(input('reset').disabled);

    await enter('height', '300');
    assert.deepEqual(stored.settings, { height: 300 });
    assert.ok(!input('reset').disabled);
});
