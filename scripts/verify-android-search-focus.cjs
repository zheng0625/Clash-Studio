const {chromium}=require('playwright')
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')
;(async()=>{
 const output=path.resolve(__dirname,'../artifacts/verification/android-search-focus-20261105')
 fs.mkdirSync(output,{recursive:true})
 const browser=await chromium.launch({headless:true,channel:'chrome'}),metrics=[],errors=[]
 try{
  for(const [width,height,theme] of [[320,740,'light'],[421,926,'dark'],[421,926,'custom'],[873,393,'light'],[768,1024,'custom']]){
   const context=await browser.newContext({viewport:{width,height},hasTouch:true}),page=await context.newPage()
   page.on('pageerror',error=>errors.push(error.message))
   await page.goto(`http://127.0.0.1:5197/ui-component-frame.html?platform=android&component=kernel${theme==='dark'?'&theme=dark':''}`)
   await page.waitForSelector('.lab-target')
   if(theme==='custom')await page.evaluate(async()=>{const t=await import('/src/theme.ts');t.saveTheme({...t.darkTheme,accent:'#C4A6FF',background:'#21182D',surface:'#33253F',selected:'#4B345F',sidebar:'#281C36',border:'#705583'})})
   const fields=[]
   const check=async(input,label)=>{
    await input.waitFor({state:'visible'})
    await input.evaluate(el=>el.scrollIntoView({block:'center'}))
    const before=await input.evaluate(el=>{const r=el.parentElement.getBoundingClientRect();return {width:r.width,height:r.height}})
    await input.focus();await page.waitForTimeout(180)
    const style=await input.evaluate(el=>{
     const s=getComputedStyle(el),parent=el.parentElement,p=getComputedStyle(parent),r=parent.getBoundingClientRect(),inner=el.getBoundingClientRect()
     const probe=document.createElement('i');probe.style.color=p.getPropertyValue('--client-accent');parent.append(probe);const accent=getComputedStyle(probe).color;probe.remove()
     return {background:s.backgroundColor,shadow:s.boxShadow,outline:s.outlineStyle,border:s.borderWidth,color:s.color,placeholder:getComputedStyle(el,'::placeholder').color,parentBackground:p.backgroundColor,parentBorder:p.borderColor,parentShadow:p.boxShadow,radius:p.borderRadius,width:r.width,height:r.height,accent,inside:inner.left>=r.left&&inner.right<=r.right&&inner.top>=r.top&&inner.bottom<=r.bottom}
    })
    assert.equal(style.background,'rgba(0, 0, 0, 0)',label)
    assert.equal(style.shadow,'none',label);assert.equal(style.outline,'none',label);assert.equal(style.border,'0px',label)
    assert.equal(style.parentBorder,style.accent,label);assert.notEqual(style.parentShadow,'none',label)
    assert.equal(style.radius,'12px',label);assert.equal(style.width,before.width,label);assert.equal(style.height,before.height,label)
    assert.ok(style.inside,label)
    if(width===421){
     const rect=await input.locator('..').boundingBox()
     const clip={x:Math.max(0,rect.x-4),y:Math.max(0,rect.y-4),width:Math.min(width-Math.max(0,rect.x-4),rect.width+8),height:rect.height+8}
     await page.screenshot({path:path.join(output,`${label}-${theme}.png`),clip})
    }
    fields.push({label,style})
    await input.evaluate(el=>el.blur())
   }
   const profile=page.locator('.overview-selection select').first()
   await profile.evaluate(select=>{for(let i=0;i<30;i++)select.add(new Option('测试项 '+i,String(i)))})
   await profile.tap()
   const menu=page.locator('.android-select-menu[open]');await menu.waitFor()
   await check(menu.getByRole('searchbox'),'menu')
   await menu.getByRole('searchbox').fill('测试项 20')
   assert.equal(await menu.getByRole('option').count(),1)
   await menu.getByRole('button',{name:'取消',exact:true}).click()
   const nav=async(i)=>{await page.locator('.mobile-navigation button').nth(i).click();await page.waitForTimeout(250)}
   await nav(1);await check(page.getByRole('searchbox',{name:'搜索节点名称',exact:true}),'proxies')
   await nav(3);await check(page.getByRole('searchbox',{name:'搜索规则或出口',exact:true}),'routing')
   await nav(4);await check(page.getByRole('searchbox',{name:'搜索设置',exact:true}),'settings')
   await page.getByRole('button',{name:'连接诊断',exact:true}).click()
   await check(page.getByRole('searchbox',{name:'搜索连接',exact:true}),'connections')
   await nav(4);await page.getByRole('tab',{name:'运行日志',exact:true}).click()
   await check(page.getByRole('textbox',{name:'搜索运行日志',exact:true}),'logs')
   metrics.push({width,height,theme,fields})
   await context.close()
  }
  assert.deepEqual(errors,[])
  fs.writeFileSync(path.join(output,'report.json'),JSON.stringify({metrics,errors},null,2))
  console.log(JSON.stringify({scenarios:metrics.length,fields:metrics.reduce((sum,item)=>sum+item.fields.length,0),errors}))
 }finally{await browser.close()}
})().catch(error=>{console.error(error);process.exitCode=1})
