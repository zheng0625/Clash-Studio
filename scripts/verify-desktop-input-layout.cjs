// Production UI with isolated workshop APIs; never changes user settings.
const {chromium}=require('playwright')
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')
;(async()=>{
 const output=path.resolve(__dirname,'../artifacts/verification/desktop-input-layout-20261105')
 fs.mkdirSync(output,{recursive:true})
 const browser=await chromium.launch({headless:true,channel:'chrome'}),results=[],errors=[]
 try{
  for(const [width,height,english,dark] of [[576,520,false,false],[720,520,true,true],[840,760,false,true],[1280,860,true,false],[1920,1080,false,false]]){
   const page=await browser.newPage({viewport:{width,height}})
   page.on('pageerror',e=>errors.push(e.message))
   await page.goto(`http://127.0.0.1:5196/ui-component-frame.html?component=kernel&scene=${english?'英文':'待启动'}${dark?'&theme=dark':''}`)
   await page.waitForSelector('.lab-target')
   await page.addStyleTag({content:'.lab-target{outline:none!important}'})
   const nav=async(id)=>{await page.locator('.liquid-dock .dock-item').nth(id).click();await page.waitForTimeout(150)}
   const focus=async(selector)=>{
    const input=page.locator(selector).first()
    await input.focus()
    const geometry=await input.evaluate(el=>{
     const wrapper=el.closest('.desk-search'),r=wrapper.getBoundingClientRect(),i=el.getBoundingClientRect(),ws=getComputedStyle(wrapper),s=getComputedStyle(el)
     return {width:r.width,height:r.height,inputOutline:s.outlineStyle,inputShadow:s.boxShadow,wrapperOutline:ws.outlineStyle,wrapperOutlineWidth:ws.outlineWidth,contains:i.left>=r.left&&i.right<=r.right&&i.top>=r.top&&i.bottom<=r.bottom,overflow:wrapper.scrollWidth-wrapper.clientWidth}
    })
    assert.equal(geometry.inputOutline,'none',JSON.stringify(geometry));assert.equal(geometry.inputShadow,'none',JSON.stringify(geometry))
    assert.equal(geometry.wrapperOutline,'solid');assert.equal(geometry.wrapperOutlineWidth,'2px')
    assert.ok(geometry.contains&&geometry.overflow<=2,JSON.stringify(geometry))
    await page.keyboard.press('Tab')
    assert.equal(await input.evaluate(el=>getComputedStyle(el.closest('.desk-search')).outlineStyle),'none')
    await input.focus()
    return geometry
   }
   const searches={}
   await nav(3);await page.waitForSelector('.node-search');searches.proxies=await focus('.node-search input')
   await page.locator('.node-search').screenshot({path:path.join(output,`search-proxies-${width}.png`)})
   await nav(4);await page.waitForSelector('.connection-controls');searches.connections=await focus('.connection-controls .desk-search input')
   await nav(6);await page.waitForSelector('.settings-finder');searches.settings=await focus('.settings-finder input')
   const card=page.locator('.proxy-settings-card')
   // Enable only the isolated preview's stopped-core settings for both languages.
   if(await card.locator('.proxy-port-controls input').isDisabled()){
    await page.evaluate(()=>{const original=window.fetch;window.fetch=async(input,init)=>{const response=await original(input,init);if(new URL(String(input),location.href).pathname==='/api/client/runtime')return Response.json({...await response.json(),running:false,active:null});return response}})
    await page.locator('.heading-buttons button').first().click()
   }
   await page.waitForFunction(()=>!document.querySelector('.proxy-port-controls input').disabled)
   await card.locator('.proxy-port-controls input').fill('65535')
   const proxy=await card.evaluate(el=>{
    const field=el.querySelector('.proxy-port-controls input'),button=el.querySelector('.proxy-port-controls button'),address=el.querySelector('.proxy-address'),code=address.querySelector('code'),copy=address.querySelector('button'),r=field.getBoundingClientRect(),b=button.getBoundingClientRect(),a=address.getBoundingClientRect(),c=code.getBoundingClientRect()
    return {portWidth:r.width,portHeight:r.height,buttonHeight:b.height,sameRow:Math.abs(r.top-b.top)<1,addressHeight:a.height,codeHeight:c.height,copyHeight:copy.getBoundingClientRect().height,addressOverflow:address.scrollWidth-address.clientWidth,cardOverflow:el.scrollWidth-el.clientWidth,fieldOverflow:field.scrollWidth-field.clientWidth}
   })
   assert.ok(proxy.portWidth>=80&&proxy.portWidth<=105&&proxy.portHeight===34&&proxy.sameRow&&Math.abs(proxy.buttonHeight-proxy.portHeight)<1,JSON.stringify({width,proxy}))
   assert.ok(proxy.addressHeight<=40&&proxy.codeHeight<=20&&proxy.copyHeight<=28&&proxy.addressOverflow<=2&&proxy.cardOverflow<=2&&proxy.fieldOverflow<=2,JSON.stringify({width,proxy}))
   await card.screenshot({path:path.join(output,`proxy-card-${width}.png`)})
   await card.locator('.proxy-port-controls input').fill('17890')
   await page.locator('.settings-tabs [role=tab]').nth(1).click();await page.waitForSelector('.log-toolbar')
   searches.logs=await focus('.log-toolbar .desk-search input')
   results.push({width,height,english,dark,searches,proxy})
   await page.close()
  }
  assert.deepEqual(errors,[])
  fs.writeFileSync(path.join(output,'report.json'),JSON.stringify({results,errors},null,2))
  console.log(JSON.stringify({scenarios:results.length,results,errors}))
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
