// Isolated Android workshop fixtures; does not start VPN or contact subscriptions.
const {chromium}=require('playwright')
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')
;(async()=>{
  const output=path.resolve(__dirname,'../artifacts/verification/android-ui-20261104')
  fs.mkdirSync(output,{recursive:true})
  const browser=await chromium.launch({headless:true,channel:process.env.BROWSER_CHANNEL||'chrome'})
  const metrics=[],errors=[]
  try{
    for(const [width,height] of [[320,740],[393,873],[430,932],[873,393],[768,1024],[1024,768]]){
      const page=await browser.newPage({viewport:{width,height}})
      page.on('pageerror',error=>errors.push(error.message))
      await page.goto((process.env.UI_PREVIEW_ORIGIN||'http://127.0.0.1:5196')+'/ui-component-frame.html?platform=android&component=kernel')
      await page.waitForSelector('.lab-target')
      await page.addStyleTag({content:'.lab-target{outline:none!important}'})
      const tablet=Math.min(width,height)>=600
      assert.equal(await page.locator('html').getAttribute('data-mobile-tier'),tablet?'tablet':'compact')
      const nav=async(label)=>{
        await page.locator('.mobile-navigation button').filter({hasText:label}).click()
        await page.waitForTimeout(250)
      }
      const item={width,height,tablet,pages:{}}
      for(const [label,id] of [['概览','home'],['订阅','subscriptions'],['代理','proxies'],['设置','settings']]){
        await nav(label)
        const geometry=await page.evaluate(id=>{
          const content=document.querySelector('.desk-content')
          const grid=document.querySelector(id==='home'?'.home-masonry':id==='settings'?'.settings-layout-grid':id==='subscriptions'?'.profile-grid':'.node-grid')
          return {overflow:content.scrollWidth-content.clientWidth,columns:grid?getComputedStyle(grid).gridTemplateColumns.split(' ').length:null}
        },id)
        assert.ok(geometry.overflow<=2,JSON.stringify({width,id,...geometry}))
        if(id!=='proxies')assert.equal(geometry.columns,tablet?2:1,JSON.stringify({width,id,...geometry}))
        item.pages[id]=geometry
        if(tablet){
          const overlap=await page.evaluate(()=>document.querySelector('.page-stage').getBoundingClientRect().right-document.querySelector('.mobile-navigation').getBoundingClientRect().left)
          assert.ok(overlap<=-8,JSON.stringify({width,id,overlap}))
        }
        if(id==='proxies'){
          assert.equal(await page.locator('.proxy-node-card').count(),0)
          await page.locator('.group-fold-toggle').first().click()
          await page.waitForSelector('.proxy-node-card')
          geometry.columns=await page.locator('.node-grid').first().evaluate(el=>getComputedStyle(el).gridTemplateColumns.split(' ').length)
          geometry.overflow=await page.locator('.desk-content').evaluate(el=>el.scrollWidth-el.clientWidth)
          assert.equal(geometry.columns,tablet?2:1)
          assert.ok(geometry.overflow<=2,JSON.stringify({width,id,...geometry}))
          const targets=await page.locator('.node-choice,.node-delay').evaluateAll(nodes=>nodes.map(el=>el.getBoundingClientRect().height))
          assert.ok(targets.every(height=>height>=44),JSON.stringify(targets))
          assert.equal(await page.locator('.node-view-toggle').count(),0)
          await page.waitForSelector('.compact-nodes')
          const compactHeight=await page.locator('.proxy-node-card').first().evaluate(el=>el.getBoundingClientRect().height)
          assert.ok(compactHeight>=44&&compactHeight<=70,JSON.stringify({width,compactHeight}))
          assert.equal(await page.locator('.node-grid').first().evaluate(el=>getComputedStyle(el).gridTemplateColumns.split(' ').length),tablet?2:1)
          await nav('概览');await nav('代理')
          assert.equal(await page.locator('.proxy-group:not(.compact-nodes)').count(),0)
          await page.screenshot({path:path.join(output,`proxies-compact-${width}.png`)})
          item.pages[id].compactHeight=compactHeight
          assert.equal(await page.locator('.delay-toolbar').isVisible(),false)
          await page.locator('.delay-fab').click()
          assert.equal(await page.locator('.delay-toolbar').isVisible(),true)
          await page.evaluate(()=>window.dispatchEvent(new Event('clash-android-back',{cancelable:true})))
          assert.equal(await page.locator('.delay-toolbar').isVisible(),false)
          assert.equal(await page.locator('.desk').getAttribute('data-ui-page'),'proxies')
          await page.locator('.delay-fab').click()
          await page.locator('.delay-fab').click()
          assert.equal(await page.locator('.delay-toolbar').isVisible(),false)
        }
        if(id==='settings'){
          await page.getByRole('searchbox',{name:'搜索设置',exact:true}).fill('DNS')
          assert.equal(await page.locator('.settings-layout-grid').evaluate(el=>getComputedStyle(el).gridTemplateColumns.split(' ').length),1)
          // Native IME shrinks height while focus and width stay stable.
          await page.setViewportSize({width,height:Math.floor(height/2)})
          await page.waitForTimeout(100)
          assert.equal(await page.locator('html').getAttribute('data-mobile-tier'),tablet?'tablet':'compact')
          await page.setViewportSize({width,height})
          await page.getByRole('searchbox',{name:'搜索设置',exact:true}).fill('')
        }
        await page.locator('.desk-content').evaluate(el=>el.scrollTop=0)
        await page.screenshot({path:path.join(output,`${id}-${width}.png`)})
      }
      metrics.push(item)
      await page.close()
    }
    assert.deepEqual(errors,[])
    fs.writeFileSync(path.join(output,'report.json'),JSON.stringify({metrics,errors},null,2))
    console.log(JSON.stringify({checked:metrics.length,pages:metrics.length*4,errors}))
  }finally{await browser.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
