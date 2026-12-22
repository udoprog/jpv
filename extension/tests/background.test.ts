import assert from 'node:assert/strict';
import { beforeEach, test } from 'node:test';

import { installChrome } from './browser.ts';

const { listeners, icons } = installChrome({ 'domain/': { enabled: false } }, [
    { id: 1, url: 'https://example.com/' },
    { id: 2, url: 'file:///home/a.html' },
    { id: 3, url: 'about:blank' },
]);

await import('../background/background.ts');

beforeEach(() => {
    icons.length = 0;
});

test('closed tabs are ignored', async () => {
    await listeners.tabActivated({ tabId: 4, windowId: 1 });
    await listeners.tabUpdated(4, {}, { id: 4, url: 'https://example.com/' });
    assert.deepEqual(icons, []);
});

test('the icon follows the settings of the page', async () => {
    await listeners.installed();
    assert.deepEqual(icons, [
        { tabId: 1, icon: '/icons/jpv-19.png' },
        { tabId: 2, icon: '/icons/jpv-disabled-19.png' },
    ]);
});

test('changed settings update the tabs of their host', async () => {
    await listeners.storageChanged({ 'domain/': { newValue: {} }, settings: { newValue: {} } });
    assert.deepEqual(icons, [{ tabId: 2, icon: '/icons/jpv-19.png' }]);
});
