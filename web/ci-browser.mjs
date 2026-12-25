import { chromium } from 'playwright'
import assert from 'node:assert/strict'

if(process.env.GITHUB_ACTIONS!=='true') throw Error('CI only')
const browser=await chromium.launch({headless:true})
try{
 const page=await browser.newPage()
 const failures=[]
 page.on('pageerror',e=>failures.push(e.name))
 await page.goto('http://127.0.0.1:18080/')
 const click=name=>page.getByRole('button',{name,exact:true}).first().click({timeout:10000})
 await page.getByLabel('管理令牌').fill(process.env.ADMIN_TOKEN)
 await click('进入控制台')
 await click('成员与订阅')
 await page.getByRole('button',{name:/创建成员/}).click()
 const modal=page.getByRole('dialog')
 await modal.getByLabel('名称').fill('BrowserFixture')
 await modal.getByRole('button',{name:'确认'}).click()
 await page.getByText('BrowserFixture',{exact:true}).waitFor({timeout:10000})
 for(const name of ['服务器','入站与路由','节点凭据','外部节点','订阅与批量分配','流量与通知','版本与备份','证书','出站资源'])await click(name)
 await click('主控维护')
 await page.getByText('运行环境',{exact:true}).waitFor({timeout:10000})
 await page.setViewportSize({width:390,height:844})
 await page.getByRole('combobox',{name:'页面',exact:true}).selectOption({label:'总览'})
 await page.getByText('在线服务器',{exact:true}).first().waitFor({timeout:10000})
 await click('明暗切换')
 await click('退出')
 await page.getByLabel('管理令牌').waitFor({timeout:10000})
 assert.deepEqual(failures,[])
}finally{await browser.close()}
