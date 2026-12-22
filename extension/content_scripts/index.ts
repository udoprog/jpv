import { Point, rectContainsAny } from './utils.js';
import { Position, findText, getBoundingElement } from './text.js';
import { Pinger } from './pinger.js';
import { Placement, placePopup } from './placement.js';
import { Settings, DomainSettings } from '../lib/lib.js';
import * as lib from '../lib/lib.js';
import * as compat from '../lib/compat.js';

const S = compat.getStorage();

const XHTML = 'http://www.w3.org/1999/xhtml';

// How long the frame may load before the service is reported as unavailable.
const LOAD_TIMEOUT = 2000;

interface OldCursor {
    element: HTMLElement;
    cursor: string;
}

interface ContentMessage {
    type: string;
}

interface PongMessage {
    type: 'pong';
    payload: string;
}

/**
 * What the frame is up to:
 * * `loading` until the service has been heard from.
 * * `open` while the service is available.
 * * `error` when it isn't, which lasts until it is heard from again.
 */
type FrameState = 'loading' | 'open' | 'error';

class Globals {
    domainSettings: DomainSettings;
    settings: Settings;
    window: Window;
    errorWindowEl: HTMLDivElement;
    iframeEl: HTMLIFrameElement;
    isSetUp: boolean;
    isVisible: boolean;
    lastElement: HTMLElement | null;
    lastPoint: Point | null;
    currentText: string | null;
    currentPointOver: number | null;
    oldCursor: OldCursor | null;
    frameState: FrameState;
    loadTimeout: number | null;
    windowRect: DOMRect | null;
    placement: Placement;
    pinger: Pinger;
    onMessageHandle: (e: MessageEvent) => void;
    onMouseMoveHandle: (e: MouseEvent) => void;
    onClickHandle: (e: MouseEvent) => void;
    onKeyUpHandle: (e: KeyboardEvent) => void;
    onVisibilityChangeHandle: (e: Event) => void;

    constructor(window: Window) {
        this.domainSettings = lib.toDomainSettings();
        this.settings = lib.toSettings();
        this.window = window;
        this.errorWindowEl = createErrorWindow(window.document);
        this.iframeEl = window.document.createElement('iframe');
        this.iframeEl.classList.add('jpv-window');
        this.isSetUp = false;
        this.isVisible = false;
        this.lastElement = null;
        this.lastPoint = null;
        this.currentText = null;
        this.currentPointOver = null;
        this.oldCursor = null;
        this.frameState = 'loading';
        this.loadTimeout = null;
        this.windowRect = null;
        this.placement = { x: 0, y: 0, width: 0, height: 0 };
        this.pinger = new Pinger(this.onTimeout.bind(this), this.onSendPing.bind(this));
        this.onMessageHandle = this.onMessage.bind(this);
        this.onMouseMoveHandle = this.onMouseMove.bind(this);
        this.onClickHandle = this.onClick.bind(this);
        this.onKeyUpHandle = this.onKeyUp.bind(this);
        this.onVisibilityChangeHandle = this.onVisibilityChange.bind(this);
    }

    onTimeout() {
        if (this.settings.debug) {
            console.debug("timeout");
        }

        // The page has dropped the popup.
        if (!this.iframeEl.isConnected) {
            this.closeWindow();
            return;
        }

        this.frameState = 'error';
        this.loadFrame();
        this.setWindowState();
    }

    /**
     * Load the frame from scratch, adding it to the page if it isn't there.
     *
     * The elements are added next to the body rather than in it, so that they
     * are left alone by pages which replace, empty or make copies of the body.
     */
    loadFrame() {
        let root = this.window.document.documentElement;

        // Adding the frame again is what loads it. Changing its `src` would
        // also add to the history of the page.
        this.iframeEl.remove();
        this.iframeEl.src = this.embedUrl();
        root.append(this.errorWindowEl, this.iframeEl);

        this.clearLoadTimeout();

        if (this.frameState !== 'error') {
            this.frameState = 'loading';
            this.loadTimeout = setTimeout(this.onLoadTimeout.bind(this), LOAD_TIMEOUT);
        }

        this.pinger.restart();
    }

    onLoadTimeout() {
        this.loadTimeout = null;
        this.frameState = 'error';
        this.setWindowState();
    }

    clearLoadTimeout() {
        if (this.loadTimeout !== null) {
            clearTimeout(this.loadTimeout);
            this.loadTimeout = null;
        }
    }

    onSendPing(payload: string) {
        if (this.iframeEl !== null && !!this.iframeEl.contentWindow) {
            this.iframeEl.contentWindow.postMessage({ type: 'ping', payload }, '*');
        }
    }

    /**
     * Reset globals to their default values.
     */
    reset() {
        this.clearCursor();
        this.isVisible = false;
        this.lastElement = null;
        this.lastPoint = null;
        this.currentText = null;
        this.currentPointOver = null;
        this.oldCursor = null;
        this.frameState = 'loading';
        this.clearLoadTimeout();
        this.windowRect = null;
        this.pinger.stop();
        this.setWindowState();
    }

    /**
     * Set a cursor for the given element.
     *
     * @param element The element to modify cursor for.
     */
    setCursor(element: HTMLElement) {
        if (this.oldCursor !== null) {
            if (this.oldCursor.element === element) {
                return;
            }

            // Restore old cursor since element has changed.
            this.oldCursor.element.style.cursor = this.oldCursor.cursor;
            this.oldCursor = null;
        }

        if (this.oldCursor === null) {
            this.oldCursor = {
                element,
                cursor: element.style.cursor,
            };

            element.style.cursor = 'pointer';
        }
    }

    /**
     * Clear the cursor that is over the current element.
     */
    clearCursor() {
        if (this.oldCursor !== null) {
            this.oldCursor.element.style.cursor = this.oldCursor.cursor;
            this.oldCursor = null;
        }
    }

    setWindowState() {
        let a: HTMLElement = this.iframeEl;
        let o: HTMLElement = this.errorWindowEl;

        if (this.frameState === 'error') {
            a = this.errorWindowEl;
            o = this.iframeEl;
        }

        if (this.isVisible) {
            a.classList.add('active');
            o.classList.remove('active');
        } else {
            a.classList.remove('active');
            o.classList.remove('active');
        }

        if (this.isVisible) {
            a.style.left = `${this.placement.x}px`;
            a.style.top = `${this.placement.y}px`;
            a.style.width = `${this.placement.width}px`;
            a.style.height = `${this.placement.height}px`;
        } else {
            a.style.left = '0px';
            a.style.right = '0px';
            a.style.width = '0px';
            a.style.height = '0px';
        }

        o.style.left = '0px';
        o.style.right = '0px';
        o.style.width = '0px';
        o.style.height = '0px';
    }

    /**
     * Place the popup by the given area of the page.
     */
    updatePlacement(rect: DOMRect) {
        this.placement = placePopup(rect, this.settings, this.settings.margin, {
            width: this.window.innerWidth,
            height: this.window.innerHeight,
        });
    }

    /**
     * Open hover window.
     */
    openWindow() {
        if (this.lastPoint === null || this.lastElement === null) {
            return;
        }

        if (this.errorWindowEl.contains(this.lastElement)) {
            return;
        }

        let element = getBoundingElement(this.lastElement) as HTMLElement | null;

        if (!element) {
            return;
        }

        let textRange = document.createRange();
        textRange.selectNodeContents(element);

        let rect = textRange.getBoundingClientRect();

        let found = findText(element, isOver(this.lastPoint));

        if (found === null) {
            return;
        }

        let { text, pointOver, start, end } = found;

        textRange.setStart(start.node, start.offset);
        textRange.setEnd(end.node, end.offset);

        this.setCursor(element);

        if (this.domainSettings.select) {
            let s = window.getSelection();

            if (s !== null) {
                if (s.rangeCount > 0) {
                    let existing = s.getRangeAt(0);
                    existing.setStart(textRange.startContainer, textRange.startOffset);
                    existing.setEnd(textRange.endContainer, textRange.endOffset);

                    for (let i = 1; i < s.rangeCount; i++) {
                        s.removeRange(s.getRangeAt(i));
                    }
                } else {
                    s.addRange(textRange);
                }
            }
        }

        let opened = !this.isVisible;
        this.isVisible = true;

        if (!this.iframeEl.isConnected) {
            this.frameState = 'loading';
            this.loadFrame();
        } else if (opened && this.frameState === 'error') {
            this.loadFrame();
        } else if (opened) {
            this.pinger.restart();
        }

        if (this.currentText != text || this.currentPointOver != pointOver) {
            this.currentText = text;
            this.currentPointOver = pointOver;
            this.postAnalyze();
        }

        this.windowRect = rect;
        this.updatePlacement(rect);

        if (this.settings.debug) {
            console.debug(this.placement);
        }

        this.setWindowState();
        return;
    }

    postAnalyze() {
        if (this.currentText === null) {
            return;
        }

        let message = { type: 'update', text: this.currentText } as UpdateMessage;

        if (this.currentPointOver !== null) {
            message.analyze_at_char = this.currentPointOver;
        }

        if (this.iframeEl.contentWindow) {
            this.iframeEl.contentWindow.postMessage(message, '*');
        }
    }

    /**
     * Close the current window.
     *
     * @returns {boolean} True if a window the user could see was closed, false
     * otherwise.
     */
    closeWindow(): boolean {
        if (!this.isVisible) {
            return false;
        }

        this.isVisible = false;
        this.pinger.stop();
        this.setWindowState();
        this.currentText = null;
        this.clearCursor();
        return this.iframeEl.isConnected;
    }

    onClick(e: MouseEvent) {
        this.lastElement = e.target as HTMLElement;
        this.lastPoint = { x: e.clientX, y: e.clientY };

        if (!e.shiftKey) {
            if (this.closeWindow()) {
                e.preventDefault();
            }

            return;
        }

        if (this.isVisible) {
            this.openWindow();
            e.preventDefault();
        }
    }

    onMessage(e: MessageEvent) {
        if (this.iframeEl.contentWindow === null) {
            return;
        }

        if (e.source !== this.iframeEl.contentWindow) {
            return;
        }

        let data = e.data as ContentMessage;

        if (this.settings.debug) {
            console.debug(data);
        }

        if (data.type === 'open') {
            this.onServiceState('open');
            this.postAnalyze();
            this.setWindowState();
        } else if (data.type === 'closed') {
            this.onServiceState('error');
            this.setWindowState();
        } else if (data.type === 'pong') {
            let data = e.data as PongMessage;
            this.pinger.receivePong(data.payload);
        }
    }

    onServiceState(state: FrameState) {
        this.clearLoadTimeout();
        this.frameState = state;

        if (this.isVisible) {
            this.pinger.restart();
        }
    }

    onMouseMove(e: MouseEvent) {
        this.lastElement = e.target as HTMLElement;
        this.lastPoint = { x: e.clientX, y: e.clientY };

        if (e.shiftKey && e.buttons === 0) {
            this.openWindow();
            e.preventDefault();
        } else {
            this.clearCursor();
        }
    }

    onKeyUp(e: KeyboardEvent) {
        if (e.key === 'Shift') {
            this.clearCursor();
        }
    }

    /**
     * Get the configured embed port.
     */
    embedUrl(): string {
        return `http://127.0.0.1:${this.settings.port}?embed=yes`;
    }

    updateSettings(settings: Settings) {
        let old = this.settings;
        this.settings = settings;

        if (this.settings.port !== old.port) {
            // Loaded from the new port once it is next needed.
            this.closeWindow();
            this.iframeEl.remove();
        }

        if (this.windowRect !== null) {
            this.updatePlacement(this.windowRect);
            this.setWindowState();
        }
    }

    async onVisibilityChange(e: Event) {
        await this.initialize();
    }

    async setUp() {
        if (this.isSetUp) {
            return;
        }

        // Documents such as SVG images and XML can't show the popup.
        if (this.window.document.documentElement?.namespaceURI !== XHTML) {
            return;
        }

        this.isSetUp = true;

        if (this.settings.debug) {
            console.debug('setting up');
        }

        this.window.addEventListener('message', this.onMessageHandle);

        this.window.document.documentElement.addEventListener('click', this.onClickHandle);
        this.window.document.documentElement.addEventListener('mousemove', this.onMouseMoveHandle);
        this.window.document.documentElement.addEventListener('keyup', this.onKeyUpHandle);
    }

    async tearDown() {
        if (!this.isSetUp) {
            return;
        }

        this.isSetUp = false;

        if (this.settings.debug) {
            console.debug('tearing down');
        }

        this.errorWindowEl.remove();
        this.iframeEl.remove();

        this.window.removeEventListener('message', this.onMessageHandle);
        this.window.document.documentElement.removeEventListener('click', this.onClickHandle);
        this.window.document.documentElement.removeEventListener('mousemove', this.onMouseMoveHandle);
        this.window.document.documentElement.removeEventListener('keyup', this.onKeyUpHandle);
        this.reset();
    }

    async initialize() {
        if (this.settings.debug) {
            console.debug(
                'initialize', {
                    domainSettings: this.domainSettings,
                    visibilityState: this.window.document.visibilityState,
                }
            );
        }

        if (this.domainSettings.enabled && this.window.document.visibilityState === 'visible') {
            await this.setUp();
        } else {
            await this.tearDown();
        }
    }

    async start() {
        this.domainSettings = await lib.loadDomainSetting(location.host);
        this.settings = await lib.loadSettings();
        this.window.document.addEventListener('visibilitychange', this.onVisibilityChangeHandle);
        this.window.document.addEventListener('focus', this.onVisibilityChangeHandle);
        this.window.document.addEventListener('blur', this.onVisibilityChangeHandle);
        await this.initialize();
    }
}

/**
 * Global variables.
 */
const G = new Globals(window);

// Start the content script.
G.start();

S.onStorageChanged.addListener(async (changes) => {
    let domainKey = `domain/${location.host}`;
    let any = false;

    if (domainKey in changes) {
        let { newValue: newSetting } = changes[`domain/${location.host}`];

        if (newSetting !== undefined) {
            G.domainSettings = lib.toDomainSettings(newSetting);
            any = true;
        }
    }

    if ('settings' in changes) {
        let { newValue: newGlobalValue } = changes['settings'];

        if (newGlobalValue !== undefined) {
            let newSettings = lib.toSettings(newGlobalValue);

            if (!lib.settingsEqual(G.settings, newSettings)) {
                G.updateSettings(newSettings);
                any = true;
            }
        }
    }

    if (any) {
        G.initialize();
    }
});

/**
 * Build the message shown when the service can't be reached.
 *
 * A frame blocked by the site or the browser looks no different from a service
 * which isn't running, so it covers both.
 */
function createErrorWindow(document: Document): HTMLDivElement {
    let title = document.createElement('div');
    title.className = 'jpv-title';
    title.textContent = 'The jpv service can\'t be reached';

    let content = document.createElement('div');
    content.className = 'jpv-content';
    content.textContent = 'Make sure it\'s running on your computer. If it is, this site or your browser might be blocking it.';

    let error = document.createElement('div');
    error.id = 'jpv-error';
    error.append(title, content);

    let element = document.createElement('div');
    element.className = 'jpv-window';
    element.append(error);
    return element;
}

interface UpdateMessage {
    type: "update",
    text: string;
    analyze_at_char?: number;
}

/**
 * Test where the given point is by the area that text covers on screen.
 */
function isOver(point: Point) {
    let range = document.createRange();

    return (start: Position, end: Position) => {
        range.setStart(start.node, start.offset);
        range.setEnd(end.node, end.offset);
        return rectContainsAny(range.getClientRects(), point);
    };
}
