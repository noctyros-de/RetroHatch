# SPDX-License-Identifier: GPL-3.0-only
# SPDX-FileCopyrightText: 2026 Noctyros
"""Opt-in real-firmware Chromium test; requires playwright and disposable external output."""
import argparse,functools,hashlib,http.server,json,os,threading,time
from pathlib import Path
from playwright.sync_api import sync_playwright
HZ=102400000
class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self,*args):pass

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--site",type=Path,required=True);p.add_argument("--rom",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True);p.add_argument("--model",default="p1",choices=["p1","p2"])
    a=p.parse_args();out=a.output.resolve();site=a.site.resolve();rom=a.rom.resolve()
    private=Path(os.environ.get("LOCALAPPDATA",Path.home()))/"RetroHatch"
    if out==private or private in out.parents or any((x/".git").exists() for x in (out,*out.parents)):
        raise ValueError("Tests require a new directory outside Git and personal RetroHatch data")
    if site.name!="retrohatch":raise ValueError("Serve the candidate below /retrohatch/")
    before=hashlib.sha256(rom.read_bytes()).hexdigest();out.mkdir(parents=True,exist_ok=False)
    server=http.server.ThreadingHTTPServer(("127.0.0.1",0),functools.partial(Quiet,directory=str(site.parent)))
    threading.Thread(target=server.serve_forever,daemon=True).start()
    url=f"http://127.0.0.1:{server.server_port}/retrohatch/";errors=[];requests=[];report={}
    with sync_playwright() as pw:
        def launch():
            c=pw.chromium.launch_persistent_context(str(out/"browser-profile"),headless=True,
                viewport={"width":390,"height":844},device_scale_factor=3,is_mobile=True,has_touch=True,
                args=["--use-gl=angle","--use-angle=swiftshader","--enable-unsafe-swiftshader"])
            page=c.pages[0];page.on("pageerror",lambda e:errors.append(str(e)))
            page.on("request",lambda r:requests.append((r.method,r.url)))
            page.goto(url);page.wait_for_function("window.RetroHatchControls?.['Import ROM']")
            return c,page
        c,page=launch();client=c.new_cdp_session(page)
        def click(name):
            r=page.evaluate("n=>window.RetroHatchControls[n]",name)
            assert r,name
            point={"x":r["x"]+r["width"]/2,"y":r["y"]+r["height"]/2}
            client.send("Input.dispatchTouchEvent",{"type":"touchStart","touchPoints":[point]})
            page.wait_for_timeout(150)
            client.send("Input.dispatchTouchEvent",{"type":"touchEnd","touchPoints":[]});page.wait_for_timeout(100)
        with page.expect_file_chooser() as fc:click("Import ROM")
        fc.value.set_files(str(rom));page.wait_for_timeout(500)
        if page.locator("dialog[open]").count():
            page.locator("select[name=model]").select_option(a.model)
            page.get_by_role("button",name="Import",exact=True).click()
        page.wait_for_function("window.RetroHatchMetrics?.instructions>1000")
        page.wait_for_timeout(2000);page.screenshot(path=str(out/"boot.png"));assert page.evaluate("window.RetroHatchMetrics.segments")>0
        client=c.new_cdp_session(page)
        for name,value in [("A",11),("B",13),("C",14)]:
            r=page.evaluate("n=>window.RetroHatchControls[n]",name);point={"x":r["x"]+r["width"]/2,"y":r["y"]+r["height"]/2}
            client.send("Input.dispatchTouchEvent",{"type":"touchStart","touchPoints":[point]})
            page.wait_for_function("v=>window.RetroHatchMetrics.keys===v",arg=value,timeout=2000)
            client.send("Input.dispatchTouchEvent",{"type":"touchEnd","touchPoints":[]})
            page.wait_for_function("window.RetroHatchMetrics.keys===15",timeout=2000)
        page.screenshot(path=str(out/"controls.png"));report["touch_inputs"]=True
        click("Pause");page.wait_for_timeout(200);page.screenshot(path=str(out/"paused.png"));t=page.evaluate("window.RetroHatchMetrics.ticks")
        page.wait_for_timeout(1200);assert page.evaluate("window.RetroHatchMetrics.ticks")==t
        click("Resume");page.wait_for_timeout(500)
        t=page.evaluate("window.RetroHatchMetrics.ticks")
        page.evaluate("() => {const t=performance.now();while(performance.now()-t<2000){}}")
        page.wait_for_timeout(300)
        delta=(page.evaluate("window.RetroHatchMetrics.ticks")-t)/HZ
        assert delta<0.7,delta;report["suspension_emulated_seconds"]=delta
        client.send("Emulation.setFocusEmulationEnabled",{"enabled":False})
        other=c.new_page();other_client=c.new_cdp_session(other)
        other_client.send("Emulation.setFocusEmulationEnabled",{"enabled":False})
        other.bring_to_front();time.sleep(.2)
        hidden=page.evaluate("document.hidden")
        if hidden:
            t=page.evaluate("window.RetroHatchMetrics.ticks");time.sleep(2)
            assert page.evaluate("window.RetroHatchMetrics.ticks")==t
        report["real_background_visibility"]=hidden
        other.close();page.bring_to_front();page.wait_for_timeout(300)
        if not hidden:
            # Playwright's focus emulation can keep headless documents visible.
            # Explicitly label the lifecycle adapter test instead of claiming a real tab switch.
            page.evaluate("Object.defineProperty(document,'hidden',{configurable:true,get:()=>true});document.dispatchEvent(new Event('visibilitychange'))")
            page.wait_for_timeout(200);t=page.evaluate("window.RetroHatchMetrics.ticks")
            page.wait_for_timeout(1200);assert page.evaluate("window.RetroHatchMetrics.ticks")==t
            page.evaluate("delete document.hidden;document.dispatchEvent(new Event('visibilitychange'))")
            page.wait_for_timeout(300);report["injected_visibility_adapter"]=True
        t=page.evaluate("window.RetroHatchMetrics.ticks");start=time.monotonic();page.wait_for_timeout(60000)
        elapsed=time.monotonic()-start;emulated=(page.evaluate("window.RetroHatchMetrics.ticks")-t)/HZ
        speed=emulated/elapsed;assert .97<speed<1.03,(emulated,elapsed);report["timing"]={"wall_seconds":elapsed,"emulated_seconds":emulated,"percent":speed*100}
        with page.expect_download() as dl:click("Export Save")
        dl.value.save_as(str(out/"export.rhstate"));assert (out/"export.rhstate").read_bytes()[:8]==b"RHCLK001"
        with page.expect_file_chooser() as fc:click("Import Save")
        fc.value.set_files(str(out/"export.rhstate"));page.wait_for_timeout(500)
        click("Save");page.wait_for_timeout(500)
        prior=page.evaluate("window.RetroHatchMetrics");report["audio"]=prior
        report["requests_local_only"]=all(method=="GET" and u.startswith(f"http://127.0.0.1:{server.server_port}/") for method,u in requests)
        assert report["requests_local_only"]
        c.close();c,page=launch();page.wait_for_function("window.RetroHatchMetrics?.ticks>0")
        restored=page.evaluate("window.RetroHatchMetrics");assert restored["ticks"]>=prior["ticks"]-HZ
        assert restored["instructions"]>=prior["instructions"]-10000
        page.screenshot(path=str(out/"reopened.png"));report["persistent_restart"]=True
        # Reload uses the same IndexedDB record, without resimulating offline time.
        page.reload();page.wait_for_function("window.RetroHatchMetrics?.ticks>0")
        assert page.evaluate("window.RetroHatchMetrics.ticks")>=prior["ticks"]-HZ
        # All controls fit phone and desktop viewport dimensions at DPR 3.
        for width,height in [(390,844),(360,640),(430,932),(1280,800)]:
            page.set_viewport_size({"width":width,"height":height});page.wait_for_function("size=>window.RetroHatchViewport.width===size[0] && Math.abs(window.RetroHatchViewport.height-size[1])<1",arg=[width,height]);page.wait_for_timeout(200)
            v=page.evaluate("window.RetroHatchViewport");rects=page.evaluate("window.RetroHatchControls")
            assert abs(v["width"]-width)<1 and abs(v["height"]-height)<1
            for name in ("A","B","C","Import ROM","Save","Export Save","Import Save","Pause","Reset"):
                r=rects[name];assert r["x"]>=0 and r["y"]>=0 and r["x"]+r["width"]<=width+1 and r["y"]+r["height"]<=height+1,(name,r,width,height)
            assert page.evaluate("document.documentElement.scrollWidth<=innerWidth")
            page.screenshot(path=str(out/f"viewport-{width}.png"))
        page.set_viewport_size({"width":390,"height":844});page.wait_for_timeout(300)
        report["reload"]=True;c.close()
    server.shutdown();assert not errors,errors
    assert hashlib.sha256(rom.read_bytes()).hexdigest()==before
    report["firmware_unchanged"]=True
    (out/"results.json").write_text(json.dumps(report,indent=2),encoding="utf-8")
    print(json.dumps(report,indent=2))
if __name__=="__main__":main()
