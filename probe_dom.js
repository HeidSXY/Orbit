// Direct CDP DOM probe - run with: node probe_dom.js
const WebSocket = require('ws');

const TARGET_ID = 'CC5DAA19922F7E201ACD214F440C11DB';
const WS_URL = `ws://127.0.0.1:9000/devtools/page/${TARGET_ID}`;

const ws = new WebSocket(WS_URL);
let id = 1;

function send(method, params = {}) {
    const msg = { id: id++, method, params };
    ws.send(JSON.stringify(msg));
    return msg.id;
}

ws.on('open', () => {
    console.log('Connected to CDP');
    send('Runtime.enable');

    setTimeout(() => {
        // Probe: find .notify-user-container and analyze DOM structure
        const probeJS = `
        (function() {
            var results = {};

            // 1. Direct search for .notify-user-container
            var notifyAll = document.querySelectorAll('.notify-user-container');
            results.notify_direct = notifyAll.length;

            // 2. Search all elements with "notify" in class name
            var notifyEls = document.querySelectorAll('[class*="notify"]');
            results.notify_class_elements = [];
            for (var i = 0; i < notifyEls.length; i++) {
                results.notify_class_elements.push({
                    tag: notifyEls[i].tagName,
                    className: (notifyEls[i].className || '').toString().substring(0, 200),
                    innerTextLen: (notifyEls[i].innerText || '').length
                });
            }

            // 3. Find chat container and inspect children
            var container = null;
            var allDivs = document.querySelectorAll('div');
            for (var j = 0; j < allDivs.length; j++) {
                var cls = (allDivs[j].className || '').toString();
                if (cls.indexOf('relative') >= 0 && cls.indexOf('flex-col') >= 0 &&
                    cls.indexOf('gap-y-3') >= 0 && cls.indexOf('px-4') >= 0) {
                    if ((allDivs[j].innerText || '').length > 5) {
                        container = allDivs[j];
                        break;
                    }
                }
            }

            if (container) {
                results.container_found = true;
                results.container_class = container.className.toString();
                results.children_count = container.children.length;
                results.children_detail = [];

                for (var k = 0; k < container.children.length; k++) {
                    var child = container.children[k];
                    var text = (child.innerText || '').trim();
                    if (text.length < 3) continue;

                    var childInfo = {
                        index: k,
                        tag: child.tagName,
                        className: (child.className || '').toString().substring(0, 300),
                        textPreview: text.substring(0, 100),
                        textLen: text.length,
                        htmlLen: (child.innerHTML || '').length,
                        hasNotify: !!child.querySelector('.notify-user-container'),
                        subChildren: child.childElementCount,
                    };

                    // First child's classes
                    if (child.children.length > 0) {
                        childInfo.firstSubClass = (child.children[0].className || '').toString().substring(0, 200);
                        if (child.children.length > 1) {
                            childInfo.secondSubClass = (child.children[1].className || '').toString().substring(0, 200);
                        }
                    }

                    results.children_detail.push(childInfo);
                }
            }

            return JSON.stringify(results, null, 2);
        })()
        `;

        send('Runtime.evaluate', {
            expression: probeJS,
            returnByValue: true,
            awaitPromise: true,
        });
    }, 500);
});

ws.on('message', (data) => {
    const msg = JSON.parse(data);
    if (msg.id && msg.result && msg.result.result && msg.result.result.value) {
        try {
            const parsed = JSON.parse(msg.result.result.value);
            console.log(JSON.stringify(parsed, null, 2));
        } catch (e) {
            console.log('Raw:', msg.result.result.value);
        }
        ws.close();
        process.exit(0);
    }
});

setTimeout(() => { console.log('Timeout'); ws.close(); process.exit(1); }, 5000);
