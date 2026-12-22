import assert from 'node:assert/strict';
import { beforeEach, test } from 'node:test';

import { installChrome } from './browser.ts';

const { stored } = installChrome();
const lib = await import('../lib/lib.ts');

const DEFAULTS = { port: 44714, debug: false, width: 400, height: 600, margin: 10 };

beforeEach(() => {
    for (let key of Object.keys(stored)) {
        delete stored[key];
    }
});

test('missing settings are the defaults', () => {
    assert.deepEqual(lib.toSettings(), DEFAULTS);
    assert.deepEqual(lib.toSettings(null), DEFAULTS);
    assert.deepEqual(lib.toSettings({ width: 500 }), { ...DEFAULTS, width: 500 });
});

test('settings are coerced without changing the input', () => {
    let data = { port: '5000', debug: 1 };
    assert.deepEqual(lib.toSettings(data), { ...DEFAULTS, port: 5000, debug: true });
    assert.deepEqual(data, { port: '5000', debug: 1 });
});

test('invalid stored numbers are the defaults', () => {
    let data = { port: 65536, width: -5, height: NaN, margin: {} };
    assert.deepEqual(lib.toSettings(data), DEFAULTS);
});

test('only whole numbers within bounds are parsed', () => {
    assert.equal(lib.parseNumberSetting('port', '1'), 1);
    assert.equal(lib.parseNumberSetting('port', ' 65535 '), 65535);
    assert.equal(lib.parseNumberSetting('margin', '0'), 0);

    for (let input of ['', ' ', 'abc', '80a', '80.5', '0', '-1', '65536', 'Infinity']) {
        assert.equal(lib.parseNumberSetting('port', input), null, input);
    }

    assert.equal(lib.parseNumberSetting('margin', ''), null);
});

test('settings are equal when every one of them is', () => {
    assert.ok(lib.settingsEqual(lib.toSettings(), lib.toSettings()));

    for (let change of [{ port: 1 }, { debug: true }, { width: 500 }, { height: 500 }, { margin: 0 }]) {
        assert.ok(!lib.settingsEqual(lib.toSettings(), lib.toSettings(change)), JSON.stringify(change));
    }
});

test('only settings which differ from the defaults are stored', async () => {
    let settings = lib.toSettings({ port: 5000, debug: true });
    await lib.saveSettings(settings);
    assert.deepEqual(stored, { settings: { port: 5000, debug: true } });
    assert.deepEqual(await lib.loadSettings(), settings);

    await lib.saveSettings(lib.toSettings());
    assert.deepEqual(stored, { settings: {} });
    assert.deepEqual(await lib.loadSettings(), DEFAULTS);
});

test('domain settings are stored by host', async () => {
    await lib.saveDomainSettings('example.com', { enabled: false, select: true });
    assert.deepEqual(stored, { 'domain/example.com': { enabled: false } });
    assert.deepEqual(await lib.loadDomainSetting('example.com'), { enabled: false, select: true });
    assert.deepEqual(await lib.loadDomainSetting('example.org'), { enabled: true, select: true });
});

test('local files share their settings', async () => {
    await lib.saveDomainSettings('', { enabled: false, select: false });
    assert.deepEqual(await lib.loadDomainSetting(''), { enabled: false, select: false });
});

test('the supported pages are those the content script runs on', () => {
    assert.equal(lib.supportedHost('https://example.com:8080/a'), 'example.com:8080');
    assert.equal(lib.supportedHost('http://example.com/'), 'example.com');
    assert.equal(lib.supportedHost('file:///home/a.html'), '');

    for (let url of [undefined, '', 'about:blank', 'chrome://extensions/', 'moz-extension://abc/a.html']) {
        assert.equal(lib.supportedHost(url), null, url);
    }
});
