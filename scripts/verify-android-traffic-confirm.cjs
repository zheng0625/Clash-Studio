// Production components, isolated workshop transport; never deletes user data.
const {chromium}=require('playwright')
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')
;(async()=>{
 const output=path.resolve(__dirname,'../artifacts/verification/android-traffic-confirm-20261104')
 fs.mkdirSync(output,{recursive:true})
 const browser=await chromium.launch({headless:true,channel:'chrome'}),results=[],errors=[]
 try{
  for(const [width,height,english,dark,stopped] of [[320,740,false,false],[320,740,true,false],[421,926,false,true],[421,926,true,false],[768,1024,false,false],[1024,768,true,true],[421,926,false,false,true]]){
   const page=await browser.newPage({viewport:{width,height}})
   page.on('pageerror',error=>errors.push(error.message))
   await page.goto(`http://127.0.0.1:5196/ui-component-frame.html?platform=android&component=traffic${english?'&scene=英文':stopped?'&scene=待启动':''}${dark?'&theme=dark':''}`)
   await page.waitForSelector('.lab-target')
   await page.waitForFunction(()=>getComputedStyle(document.querySelector('.bandwidth-readings')).gridTemplateColumns.split(' ').length===3)
   await page.evaluate(()=>document.fonts.ready)
   await page.waitForTimeout(200)
   await page.addStyleTag({content:'.lab-target{outline:none!important}'})
   const geometry=await page.locator('.bandwidth-card').evaluate(card=>{
    const labels=[...card.querySelectorAll('.bandwidth-readings>div>span')].map(el=>el.getBoundingClientRect().top)
    const values=[...card.querySelectorAll('.bandwidth-readings>div strong')].map(el=>el.getBoundingClientRect().top)
    return {height:card.getBoundingClientRect().height,labels,values,overflow:card.scrollWidth-card.clientWidth}
   })
   assert.ok(Math.max(...geometry.labels)-Math.min(...geometry.labels)<1,JSON.stringify(geometry))
   assert.ok(Math.max(...geometry.values)-Math.min(...geometry.values)<1,JSON.stringify(geometry))
   assert.ok(geometry.height<=(english&&width===320?205:180),JSON.stringify(geometry))
   assert.ok(geometry.overflow<=2,JSON.stringify(geometry))
   assert.ok(await page.locator('.network-count-button').evaluate(el=>el.getBoundingClientRect().height>=44))
   await page.locator('.network-expanded summary').click()
   assert.equal(await page.locator('.network-expanded').evaluate(el=>el.open),true)
   await page.locator('.network-expanded summary').click()
   await page.locator('.bandwidth-card').screenshot({path:path.join(output,`traffic-${width}-${english?'en':'zh'}.png`)})
   // A running profile cannot be deleted. Simulate a stopped core through the
   // workshop transport, retaining the production delete guard and dialog path.
   await page.evaluate(()=>{
    const fetch=window.fetch
    window.fetch=async(input,init)=>{
     const response=await fetch(input,init)
     if(new URL(String(input),location.href).pathname==='/api/client/runtime'){
      const runtime=await response.json()
      return Response.json({...runtime,running:false,active:null})
     }
     return response
    }
   })
   await page.locator('.heading-buttons button').first().click()
   await page.waitForTimeout(200)
   await page.locator('.mobile-navigation button').nth(2).click()
   await page.waitForSelector('.profile-card')
   const profileCount=await page.locator('.profile-card').count()
   await page.locator('.profile-card .danger').first().click()
   const dialog=page.locator('dialog.confirm-dialog[open]')
   await dialog.waitFor()
   const dialogSize=await dialog.evaluate(el=>({width:el.getBoundingClientRect().width,height:el.getBoundingClientRect().height,overflow:el.scrollWidth-el.clientWidth,focusCancel:document.activeElement?.hasAttribute('data-confirm-cancel')}))
   assert.ok(dialogSize.width<=340&&dialogSize.height<=220,JSON.stringify(dialogSize))
   assert.ok(dialogSize.overflow<=2&&dialogSize.focusCancel,JSON.stringify(dialogSize))
   await page.screenshot({path:path.join(output,`confirm-${width}-${english?'en':'zh'}.png`)})
   await dialog.locator('[data-confirm-cancel]').click()
   await dialog.waitFor({state:'detached'})
   assert.equal(await page.locator('.profile-card').count(),profileCount)
   await page.locator('.profile-card .danger').first().click()
   await dialog.waitFor()
   await dialog.locator('.app-dialog-heading p').evaluate(el=>el.textContent='很长的订阅名称 / Very long subscription name '.repeat(80))
   const longSize=await dialog.evaluate(el=>({height:el.getBoundingClientRect().height,width:el.getBoundingClientRect().width,overflow:el.scrollWidth-el.clientWidth,footerVisible:el.querySelector('.app-dialog-footer').getBoundingClientRect().bottom<=innerHeight}))
   assert.ok(longSize.height<=height-32&&longSize.overflow<=2&&longSize.footerVisible,JSON.stringify(longSize))
   await page.keyboard.press('Escape')
   await dialog.waitFor({state:'detached'})
   results.push({width,height,english,dark,stopped:!!stopped,traffic:geometry,confirm:dialogSize,longName:longSize})
   await page.close()
  }
  assert.deepEqual(errors,[])
  fs.writeFileSync(path.join(output,'report.json'),JSON.stringify({results,errors},null,2))
  console.log(JSON.stringify({scenarios:results.length,results,errors}))
 }finally{await browser.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
