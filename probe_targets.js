// Probe all CDP targets to find chat content
const http = require('http');
const WebSocket = require('ws');

function getJson(url) {
    return new Promise((resolve) => {
        http.get(url, (res) => {
            let data = '';
            res.on('data', chunk => data += chunk);
            res.on('end', () => {
                try { resolve(JSON.parse(data)); } catch (e) { resolve([]); }
            });
        }).on('error', () => resolve([]));
    });
}

async function probeTarget(wsUrl, label) {
    return new Promise((resolve) => {
        const ws = new WebSocket(wsUrl);
        let idCounter = 1;
        const contexts = [];

        ws.on('open', async () => {
            // Enable Runtime to get context events
            ws.send(JSON.stringify({ id: idCounter++, method: 'Runtime.enable', params: {} }));
        });

        ws.on('message', (msg) => {
            const data = JSON.parse(msg);
            if (data.method === 'Runtime.executionContextCreated') {
                contexts.push(data.params.context);
            }
        });

        setTimeout(async () => {
            console.log(`\n=== ${label} (${contexts.length} contexts) ===`);

            // Probe main context (the default one)
            const js = `(function(){
                var c=document.getElementById('cascade');
                var nc=document.querySelectorAll('.notify-user-container').length;
                var wv=document.querySelectorAll('webview').length;
                var ifr=document.querySelectorAll('iframe').length;
                var body=document.body?document.body.innerText.substring(0,200):'NO BODY';
                return JSON.stringify({cascade:!!c,clen:c?c.outerHTML.length:0,notify:nc,wv:wv,ifr:ifr,body:body});
            })()`;

            // Try first 3 contexts
            for (const ctx of contexts.slice(0, 3)) {
                const reqId = idCounter++;
                ws.send(JSON.stringify({
                    id: reqId, method: 'Runtime.evaluate',
                    params: { expression: js, contextId: ctx.id, returnByValue: true }
                }));

                await new Promise(r => {
                    const handler = (msg) => {
                        const d = JSON.parse(msg);
                        if (d.id === reqId) {
                            ws.off('message', handler);
                            const val = d.result?.result?.value;
                            if (val) {
                                try {
                                    const info = JSON.parse(val);
                                    console.log(`  ctx ${ctx.id} (${ctx.origin?.substring(0, 25) || '?'}/${ctx.name?.substring(0, 15) || '?'}):`)
                                    console.log(`    cascade=${info.cascade} clen=${info.clen} notify=${info.notify} webviews=${info.wv} iframes=${info.ifr}`);
                                    if (info.cascade) console.log(`    *** FOUND CASCADE! HTML length: ${info.clen} ***`);
                                    console.log(`    body: ${info.body?.substring(0, 100)}`);
                                } catch (e) {
                                    console.log(`  ctx ${ctx.id}: raw=${val.substring?.(0, 100)}`);
                                }
                            } else {
                                console.log(`  ctx ${ctx.id}: error=${JSON.stringify(d.error?.message || d.result)?.substring(0, 80)}`);
                            }
                            r();
                        }
                    };
                    ws.on('message', handler);
                    setTimeout(r, 2000); // timeout
                });
            }

            ws.close();
            resolve();
        }, 1500); // wait for contexts
    });
}

(async () => {
    const targets = await getJson('http://127.0.0.1:9000/json/list');
    const pages = targets.filter(t => t.type === 'page');
    console.log(`Found ${pages.length} page targets`);

    for (const t of pages) {
        await probeTarget(t.webSocketDebuggerUrl, t.title || 'Untitled');
    }

    process.exit(0);
})();
