"""Explicit-consent, one-peer localhost Pipecat sidecar (experimental)."""
import asyncio
import hmac
import os
import secrets
import sys
from pathlib import Path
from bridge import Bridge

def main():
    if sys.argv[1:] != ['--live-local-mic']: return 2
    # Preserve the Rust protocol pipe. Framework diagnostics belong on stderr.
    protocol=sys.stdout
    sys.stdout=sys.stderr
    from loguru import logger
    logger.remove()
    logger.add(sys.stderr,level='WARNING')
    os.environ['HF_HUB_OFFLINE']='1'
    os.environ['TRANSFORMERS_OFFLINE']='1'
    async def run():
        from aiohttp import web
        from pipecat.pipeline.worker import PipelineParams, PipelineWorker, ProcessorUnusablePolicy
        from pipecat.workers.runner import WorkerRunner
        from pipecat.transports.smallwebrtc.connection import SmallWebRTCConnection
        from pipecat.transports.smallwebrtc.transport import SmallWebRTCTransport
        from pipecat.transports.base_transport import TransportParams
        from voice_pipeline import make_pipeline, services
        done=asyncio.Event()
        token=secrets.token_hex(24)
        state={'claimed':False,'peer':None,'runner':None,'task':None,'origin':None}
        def emit(event):
            print(event,file=protocol,flush=True)
            if event=='STOP': done.set()
        bridge=Bridge(emit)
        assets=Path(os.environ['OPENDIVE_PIPECAT_ASSETS'])
        if not assets.is_absolute(): raise ValueError('absolute assets path required')
        # Prepare the local models before publishing the consent URL. This does
        # not open a microphone; it avoids losing the first words to cold setup.
        prepared=services(assets)
        def check(request):
            if request.host!=state['origin'].split('://',1)[1]: raise web.HTTPForbidden()
            if request.headers.get('Origin')!=state['origin']: raise web.HTTPForbidden()
            if not hmac.compare_digest(request.headers.get('X-OpenDive-Session',''),token): raise web.HTTPForbidden()
        async def index(request):
            if request.host!=state['origin'].split('://',1)[1]: raise web.HTTPForbidden()
            return web.Response(text=Path(__file__).with_name('client.html').read_text(encoding='utf8'),
                content_type='text/html',headers={'Cache-Control':'no-store','Referrer-Policy':'no-referrer',
                  'Content-Security-Policy':"default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; media-src 'self' blob:; frame-ancestors 'none'; base-uri 'none'"})
        async def offer(request):
            check(request)
            if state['claimed'] or done.is_set(): raise web.HTTPConflict()
            state['claimed']=True
            try:
                data=await request.json()
                if set(data)!={'sdp','type'} or data['type']!='offer' or not isinstance(data['sdp'],str) or len(data['sdp'])>64000:
                    raise ValueError('bad offer')
                # Accept only an audio offer plus a local data channel.
                if data['sdp'].count('m=audio ')!=1 or 'm=video ' in data['sdp']:
                    raise ValueError('audio-only offer required')
                peer=SmallWebRTCConnection(ice_servers=[])
                state['peer']=peer
                await asyncio.wait_for(peer.initialize(sdp=data['sdp'],type='offer'),15)
                transport=SmallWebRTCTransport(peer,TransportParams(audio_in_enabled=True,audio_out_enabled=True,
                    audio_in_sample_rate=16000,audio_out_sample_rate=24000))
                pipeline=make_pipeline(transport,assets,bridge,prepared=prepared)
                worker=PipelineWorker(pipeline,params=PipelineParams(audio_in_sample_rate=16000,audio_out_sample_rate=24000),
                    processor_unusable_policy=ProcessorUnusablePolicy.END)
                runner=WorkerRunner(handle_sigint=False)
                state['runner']=runner
                await runner.add_workers(worker)
                @transport.event_handler('on_client_disconnected')
                async def disconnected(*args): bridge.stop()
                async def drive():
                    try: await runner.run()
                    finally: bridge.stop()
                state['task']=asyncio.create_task(drive())
                answer=peer.get_answer()
                if not answer: raise RuntimeError('no SDP answer')
                return web.json_response(answer)
            except Exception as e:
                print('local offer failed: '+type(e).__name__,file=sys.stderr,flush=True)
                bridge.stop()
                raise web.HTTPBadRequest()
        async def stop(request):
            check(request)
            bridge.stop()
            return web.json_response({'stopped':True})
        app=web.Application(client_max_size=65536)
        app.add_routes([web.get('/',index),web.post('/offer',offer),web.post('/stop',stop)])
        server=web.AppRunner(app,access_log=None)
        await server.setup()
        site=web.TCPSite(server,'127.0.0.1',0)
        await site.start()
        port=server.addresses[0][1]
        state['origin']='http://127.0.0.1:'+str(port)
        print('G5_LOCAL_URL '+state['origin']+'/#'+token,file=sys.stderr,flush=True)
        try:
            await asyncio.wait_for(done.wait(),timeout=120)
        except asyncio.TimeoutError: pass
        finally:
            bridge.stop()
            if state['runner'] is not None:
                try: await asyncio.wait_for(state['runner'].cancel(),3)
                except Exception: pass
            if state['task'] is not None:
                try: await asyncio.wait_for(state['task'],5)
                except (Exception,asyncio.CancelledError): pass
            if state['peer'] is not None:
                try: await asyncio.wait_for(state['peer'].disconnect(),3)
                except Exception: pass
            await server.cleanup()
    try: asyncio.run(run());return 0
    except Exception as e:
        print('local voice fault: '+type(e).__name__,file=sys.stderr,flush=True)
        return 1
if __name__=='__main__':sys.exit(main())
