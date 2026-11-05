const {chromium}=require('playwright')
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')
;(async()=>{
 const output=path.resolve(__dirname,'../artifacts/verification/android-compact-settings-20261105')
 fs.mkdirSync(output,{recursive:true})
 const browser=await chromium.launch({headless:true,channel:'chrome'}),metrics=[],errors=[]
 try{
  for(const [width,height,android] of [[320,740,true],[421,926,true],[873,393,true],[768,1024,true],[1024,768,true],[840,760,false]]){
   const page=await browser.newPage({viewport:{width,height}})
   page.on('pageerror',error=>errors.push(error.message))
   const origin=process.env.UI_PREVIEW_ORIGIN||'http://127.0.0.1:5197'
   await page.goto(origin+`/ui-component-frame.html?component=kernel${android?'&platform=android':''}`)
   await page.waitForSelector('.lab-target')
   const nav=async(index)=>{
    await page.locator(android?'.mobile-navigation button':'.liquid-dock .dock-item').nth(index).click()
    await page.waitForTimeout(250)
   }
   await nav(android?1:3)
   await page.waitForSelector('.proxy-group')
   await page.locator('.group-fold-toggle').first().click()
   await page.waitForSelector('.proxy-node-card')
   if(android){
    assert.equal(await page.locator('.node-view-toggle').count(),0)
    assert.equal(await page.locator('.proxy-group:not(.compact-nodes)').count(),0)
   }else{
    assert.equal(await page.locator('.node-view-toggle').count(),1)
    await page.locator('.node-view-toggle').click()
    assert.ok(await page.locator('.compact-nodes').count()>0)
    await page.locator('.node-view-toggle').click()
    assert.equal(await page.locator('.compact-nodes').count(),0)
   }
   await nav(android?4:6)
   await page.waitForSelector('#settings-network')
   const order=await page.evaluate(()=>{
    const rect=id=>{const e=document.getElementById('settings-'+id),r=e.getBoundingClientRect();return {top:r.top,bottom:r.bottom,left:r.left}}
    return {columns:getComputedStyle(document.querySelector('.settings-layout-grid')).gridTemplateColumns.split(' ').length,connection:rect('connection'),network:rect('network'),appearance:rect('appearance'),forms:document.querySelectorAll('#settings-network').length}
   })
   assert.equal(order.forms,1)
   if(android&&Math.min(width,height)<600){
    assert.equal(order.columns,1)
    assert.ok(order.network.top>=order.connection.bottom&&order.network.bottom<=order.appearance.top,JSON.stringify(order))
   }else{
    assert.equal(order.columns,2)
    assert.ok(order.network.left>order.connection.left,JSON.stringify(order))
   }
   await page.screenshot({path:path.join(output,`settings-${android?'android':'desktop'}-${width}.png`)})
   if(android){
    const query=page.getByRole('searchbox',{name:'搜索设置',exact:true})
    await query.fill('DNS')
    assert.equal(await page.locator('#settings-network').isVisible(),true)
    assert.equal(await page.locator('#settings-network').count(),1)
    await page.getByRole('button',{name:'DNS 覆写设置',exact:true}).first().click()
    await page.locator('dialog[open]').waitFor()
    await page.locator('dialog[open] .app-dialog-heading button').click()
    await query.fill('')
    const control=page.getByRole('switch',{name:'IPv6 支持',exact:true})
    const initial=await control.getAttribute('aria-checked')
    await control.click()
    await page.locator('#settings-network').evaluate(el=>el.dataset.testIdentity='original')
    const destination=Math.min(width,height)>=600?{width:421,height:926}:{width:1024,height:768}
    await page.setViewportSize(destination)
    await page.waitForTimeout(250)
    assert.equal(await page.locator('#settings-network').getAttribute('data-test-identity'),'original')
    assert.notEqual(await control.getAttribute('aria-checked'),initial)
    assert.equal(await page.locator('.settings-save-bar').isVisible(),true)
    await page.setViewportSize({width,height})
    await page.waitForTimeout(250)
    assert.equal(await page.locator('#settings-network').getAttribute('data-test-identity'),'original')
    assert.notEqual(await control.getAttribute('aria-checked'),initial)
    await control.click()
   }
   metrics.push({width,height,android,order,preservedDraft:android})
   await page.close()
  }
  assert.deepEqual(errors,[])
  fs.writeFileSync(path.join(output,'report.json'),JSON.stringify({metrics,errors},null,2))
  console.log(JSON.stringify({scenarios:metrics.length,metrics,errors}))
 }finally{await browser.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
