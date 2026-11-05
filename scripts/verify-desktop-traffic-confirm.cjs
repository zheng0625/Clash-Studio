// Isolated workshop transport, production components; never deletes user data.
const {chromium}=require('playwright')
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')
;(async()=>{
 const output=path.resolve(__dirname,'../artifacts/verification/desktop-traffic-confirm-20261104')
 fs.mkdirSync(output,{recursive:true})
 const browser=await chromium.launch({headless:true,channel:'chrome'}),results=[],errors=[]
 try{
  for(const [width,height,english,dark,stopped] of [[576,520,false,false],[720,520,true,false],[840,760,false,true],[1280,860,false,false],[1280,860,true,true],[1920,1080,false,false],[720,520,false,false,true]]){
   const page=await browser.newPage({viewport:{width,height}})
   page.on('pageerror',error=>errors.push(error.message))
   await page.goto(`${process.env.UI_PREVIEW_ORIGIN||'http://127.0.0.1:5196'}/ui-component-frame.html?component=traffic${english?'&scene=英文':stopped?'&scene=待启动':''}${dark?'&theme=dark':''}`)
   await page.waitForSelector('.lab-target')
   await page.evaluate(()=>document.fonts.ready)
   await page.waitForTimeout(250)
   await page.addStyleTag({content:'.lab-target{outline:none!important}'})
   const traffic=await page.locator('.bandwidth-card').evaluate(card=>({
    height:card.getBoundingClientRect().height,
    columns:getComputedStyle(card.querySelector('.bandwidth-readings')).gridTemplateColumns.split(' ').length,
    labels:[...card.querySelectorAll('.bandwidth-readings>div>span')].map(el=>el.getBoundingClientRect().top),
    values:[...card.querySelectorAll('.bandwidth-readings strong')].map(el=>el.getBoundingClientRect().top),
    overflow:card.scrollWidth-card.clientWidth,
    valueOverflow:[...card.querySelectorAll('.bandwidth-readings>div')].map(el=>el.scrollWidth-el.clientWidth)
   }))
   assert.equal(traffic.columns,3)
   assert.ok(Math.max(...traffic.labels)-Math.min(...traffic.labels)<1,JSON.stringify(traffic))
   assert.ok(Math.max(...traffic.values)-Math.min(...traffic.values)<1,JSON.stringify(traffic))
   assert.ok(traffic.height<=205&&traffic.overflow<=2&&traffic.valueOverflow.every(x=>x<=2),JSON.stringify(traffic))
   await page.locator('.network-expanded summary').click()
   assert.equal(await page.locator('.network-expanded').evaluate(el=>el.open),true)
   assert.ok(await page.locator('.bandwidth-card').evaluate((el,h)=>el.getBoundingClientRect().height>h,traffic.height))
   await page.locator('.network-expanded summary').click()
   await page.screenshot({path:path.join(output,`traffic-${width}-${english?'en':'zh'}-${stopped?'stopped':'running'}.png`)})
   await page.locator('.network-count-button').click()
   await page.waitForSelector('.desk[data-ui-page=connections]')
   // Keep the production delete guard, with a stopped workshop core.
   await page.evaluate(()=>{
    const fetch=window.fetch
    window.fetch=async(input,init)=>{
     const response=await fetch(input,init)
     if(new URL(String(input),location.href).pathname==='/api/client/runtime')return Response.json({...await response.json(),running:false,active:null})
     return response
    }
   })
   await page.locator('.heading-buttons button').first().click()
   await page.locator('.liquid-dock .dock-item').filter({hasText:english?'Subscriptions':'订阅'}).click()
   await page.waitForSelector('.profile-card')
   const count=await page.locator('.profile-card').count(),trigger=page.locator('.profile-card .danger').first()
   await trigger.click()
   const dialog=page.locator('dialog.confirm-dialog[open]')
   await dialog.waitFor()
   const confirm=await dialog.evaluate(el=>{const r=el.getBoundingClientRect();return {width:r.width,height:r.height,x:r.x,y:r.y,overflow:el.scrollWidth-el.clientWidth,focusCancel:document.activeElement?.hasAttribute('data-confirm-cancel')}})
   assert.ok(confirm.width<=360&&confirm.height<=205&&confirm.overflow<=2&&confirm.focusCancel,JSON.stringify(confirm))
   assert.ok(Math.abs(confirm.x+confirm.width/2-width/2)<1&&Math.abs(confirm.y+confirm.height/2-height/2)<1,JSON.stringify(confirm))
   await page.screenshot({path:path.join(output,`confirm-${width}-${english?'en':'zh'}.png`)})
   await dialog.locator('[data-confirm-cancel]').click()
   await dialog.waitFor({state:'detached'})
   assert.equal(await page.locator('.profile-card').count(),count)
   assert.equal(await trigger.evaluate(el=>el===document.activeElement),true)
   await trigger.click();await dialog.waitFor()
   await dialog.locator('.app-dialog-heading p').evaluate(el=>el.textContent='超长订阅名称 / Very long subscription name '.repeat(80))
   const longName=await dialog.evaluate(el=>({height:el.getBoundingClientRect().height,overflow:el.scrollWidth-el.clientWidth,footerBottom:el.querySelector('.app-dialog-footer').getBoundingClientRect().bottom,scrollable:el.querySelector('.app-dialog-heading>div').scrollHeight>el.querySelector('.app-dialog-heading>div').clientHeight}))
   assert.ok(longName.height<=height-32&&longName.overflow<=2&&longName.footerBottom<=height&&longName.scrollable,JSON.stringify(longName))
   await page.keyboard.press('Escape');await dialog.waitFor({state:'detached'})
   await trigger.click();await dialog.waitFor();await dialog.locator('.app-dialog-heading>button').click();await dialog.waitFor({state:'detached'})
   results.push({width,height,english,dark,stopped:!!stopped,traffic,confirm,longName})
   await page.close()
  }
  assert.deepEqual(errors,[])
  fs.writeFileSync(path.join(output,'report.json'),JSON.stringify({results,errors},null,2))
  console.log(JSON.stringify({scenarios:results.length,results,errors}))
 }finally{await browser.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
