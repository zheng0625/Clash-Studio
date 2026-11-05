// Uses the isolated UI workshop transport; never calls the real backend or core.
const {chromium}=require('playwright')
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')

;(async()=>{
  const output=path.resolve(__dirname,'../artifacts/verification/desktop-minimum-tun-20261104')
  fs.mkdirSync(output,{recursive:true})
  const browser=await chromium.launch({headless:true,channel:process.env.BROWSER_CHANNEL||'chrome'})
  const metrics=[],errors=[]
  try{
    const page=await browser.newPage({viewport:{width:720,height:520}})
    page.on('pageerror',error=>errors.push(error.message))
    await page.goto((process.env.UI_PREVIEW_ORIGIN||'http://127.0.0.1:5196')+'/ui-component-frame.html?component=kernel')
    await page.waitForSelector('.lab-target')
    await page.addStyleTag({content:'.lab-target{outline:none!important}'})
    await page.evaluate(()=>{
      const fetch=window.fetch
      window.__folderCalls=[]
      const invoke=window.__TAURI_INTERNALS__.invoke
      window.__TAURI_INTERNALS__.invoke=(command,args)=>{
        if(command==='open_subscription_folder'){window.__folderCalls.push(command);return Promise.resolve(null)}
        return invoke(command,args)
      }
      window.fetch=async(input,init)=>{
        const p=new URL(String(input),location.href).pathname
        if(p==='/api/client/proxy-catalog'){
          const proxies=Object.fromEntries(Array.from({length:36},(_,i)=>{
            const name=`香港 · 高速节点 ${String(i+1).padStart(2,'0')} · 测试长名称`
            return [name,{name,type:'Shadowsocks'}]
          }))
          const names=Object.keys(proxies)
          for(const [name,type] of [['节点选择','Selector'],['自动选择','URLTest'],['流媒体','Selector']]){
            proxies[name]={name,type,all:names,now:names[0]}
          }
          return Response.json({proxies,key:'layout',live:true,has_providers:false,profile_revision:1,workspace_revision:1})
        }
        return fetch(input,init)
      }
    })
    const nav=async(label)=>{
      await page.locator('.liquid-dock .dock-item').filter({hasText:label}).click()
      await page.waitForTimeout(180)
    }
    await nav('代理')
    await page.getByRole('button',{name:'刷新节点列表',exact:true}).click()
    await page.waitForFunction(()=>document.querySelectorAll('.proxy-group').length===3)
    await page.waitForSelector('.proxy-group')
    assert.equal(await page.locator('.proxy-node-card').count(),0,'groups start folded')
    assert.equal(await page.locator('.group-fold-toggle[aria-expanded=false]').count(),3)
    assert.equal(await page.locator('.delay-toolbar').isVisible(),false)
    await page.getByRole('button',{name:'测速选项',exact:true}).click()
    assert.equal(await page.locator('.delay-toolbar').isVisible(),true)
    await page.getByRole('button',{name:'测速选项',exact:true}).click()
    assert.equal(await page.locator('.delay-toolbar').isVisible(),false)
    await page.locator('.desk-content').evaluate(element=>element.scrollTop=0)
    await page.screenshot({path:path.join(output,'proxies-collapsed-720.png')})
    await page.locator('.group-fold-toggle').first().click()
    await page.waitForSelector('.proxy-node-card')
    assert.equal(await page.locator('.proxy-node-card').count(),36)
    await nav('概览');await nav('代理')
    assert.equal(await page.locator('.group-fold-toggle[aria-expanded=true]').count(),1,'fold choice survives remount')
    for(const [width,height] of [[576,520],[640,520],[720,520],[840,760],[1280,860]]){
      await page.setViewportSize({width,height})
      await page.waitForTimeout(150)
      await page.getByRole('button',{name:'测速选项',exact:true}).click()
      const benchmarkHeight=await page.locator('.delay-toolbar').evaluate(element=>element.getBoundingClientRect().height)
      assert.ok(benchmarkHeight<=80,JSON.stringify({width,benchmarkHeight}))
      await page.locator('.desk-content').evaluate(element=>element.scrollTop=0)
      await page.screenshot({path:path.join(output,`proxies-tools-${width}.png`)})
      await page.getByRole('button',{name:'测速选项',exact:true}).click()
      await page.locator('.desk-content').evaluate(element=>element.scrollTop=0)
      const geometry=await page.evaluate(()=>{
        const grid=document.querySelector('.node-grid'),card=document.querySelector('.proxy-node-card')
        return {columns:getComputedStyle(grid).gridTemplateColumns.split(' ').length,
          cardHeight:card.getBoundingClientRect().height,nodeFont:getComputedStyle(card.querySelector('strong')).fontSize,
          foldedHeight:document.querySelectorAll('.proxy-group')[1].getBoundingClientRect().height,
          toolbarBottom:document.querySelector('.proxy-group').getBoundingClientRect().top,
          mobile:document.documentElement.hasAttribute('data-mobile-tier')}
      })
      assert.equal(geometry.mobile,false)
      assert.ok(geometry.columns>=(width>=720?3:2),JSON.stringify({width,...geometry}))
      if(width<=840)assert.ok(geometry.toolbarBottom<=230,JSON.stringify({width,...geometry}))
      assert.ok(geometry.cardHeight<=80,JSON.stringify({width,...geometry}))
      assert.ok(geometry.foldedHeight<=90,JSON.stringify({width,...geometry}))
      await page.locator('.desk-content').evaluate(element=>element.scrollTop=0)
      await page.screenshot({path:path.join(output,`proxies-${width}.png`)})
      const current={width,height,proxies:geometry,benchmarkHeight}
      metrics.push(current)
      for(const [label,id] of [['概览','home'],['订阅','subscriptions'],['模块','modules'],['代理','proxies'],['连接','connections'],['配置工作台','studio'],['设置与日志','settings']]){
        await nav(label)
        await page.waitForFunction(id=>document.querySelector('.desk').dataset.uiPage===id,id)
        const overflow=await page.evaluate(()=>{
          const content=document.querySelector('.desk-content')
          return {document:document.documentElement.scrollWidth-window.innerWidth,content:content.scrollWidth-content.clientWidth}
        })
        assert.ok(overflow.document<=2&&overflow.content<=2,JSON.stringify({width,id,overflow}))
        if(id==='subscriptions'){
          const sizes=await page.locator('.profile-card,.add-profile').evaluateAll(cards=>cards.map(card=>({width:card.getBoundingClientRect().width,height:card.getBoundingClientRect().height})))
          if(width===720)assert.ok(sizes.every(card=>card.width<400),JSON.stringify(sizes))
          assert.equal(await page.getByRole('button',{name:'打开订阅文件夹',exact:true}).count(),1)
          await page.getByRole('button',{name:'打开订阅文件夹',exact:true}).click()
          await page.screenshot({path:path.join(output,`subscriptions-${width}.png`)})
        }
        if(id==='home'||id==='settings'){
          const grid=page.locator(id==='home'?'.home-masonry':'.settings-layout-grid')
          const columns=await grid.evaluate(element=>getComputedStyle(element).gridTemplateColumns.split(' ').length)
          assert.equal(columns,2,JSON.stringify({width,id,columns}))
          current[id]={columns}
          await page.locator('.desk-content').evaluate(element=>element.scrollTop=0)
          await page.screenshot({path:path.join(output,`${id}-${width}.png`)})
        }
      }
      await nav('代理')
    }
    assert.equal(await page.evaluate(()=>window.__folderCalls.length),5)
    assert.deepEqual(errors,[])
    fs.writeFileSync(path.join(output,'browser-report.json'),JSON.stringify({status:'passed',metrics,desktop_pages:35,folder_command:'mocked and verified',page_errors:errors},null,2))
    console.log(JSON.stringify({status:'passed',metrics,output}))
  }finally{await browser.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
