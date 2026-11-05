<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, useId } from 'vue'
import { Check, Search, X } from 'lucide-vue-next'
import { t } from './i18n'

type Choice={index:number;value:string;label:string;group:string;disabled:boolean}
const id=useId(),dialog=ref<HTMLDialogElement>(),list=ref<HTMLElement>()
const source=shallowRef<HTMLSelectElement>(),choices=ref<Choice[]>([]),selected=ref(-1),caption=ref(''),query=ref('')
const filtered=computed(()=>choices.value.filter(item=>item.label.toLocaleLowerCase().includes(query.value.trim().toLocaleLowerCase())))
let observer:MutationObserver|undefined,ticket=0
function read(){
  const select=source.value
  if(!select?.isConnected||select.disabled||select.closest('[inert]')){close();return}
  choices.value=Array.from(select.options,(option,index)=>({index,value:option.value,label:option.label,group:option.parentElement instanceof HTMLOptGroupElement?option.parentElement.label:'',disabled:option.disabled||(option.parentElement instanceof HTMLOptGroupElement&&option.parentElement.disabled)}))
  selected.value=select.selectedIndex
}
function close(restore=true){
  ++ticket;observer?.disconnect();observer=undefined
  if(dialog.value?.open)dialog.value.close()
  const select=source.value
  select?.removeAttribute('aria-expanded');select?.removeAttribute('aria-controls')
  source.value=undefined;query.value=''
  if(restore&&select?.isConnected&&!select.disabled)select.focus({preventScroll:true})
}
async function show(select:HTMLSelectElement){
  if(source.value===select&&dialog.value?.open)return
  close(false)
  source.value=select;caption.value=select.getAttribute('aria-label')||''
  if(!caption.value&&select.labels?.length){const label=select.labels[0]!.cloneNode(true) as HTMLElement;label.querySelectorAll('select,input,button,svg').forEach(el=>el.remove());caption.value=label.textContent?.trim()||''}
  caption.value ||= t('选择选项')
  read();if(!source.value)return
  const current=++ticket
  await nextTick();if(current!==ticket||!select.isConnected)return
  dialog.value?.showModal()
  select.setAttribute('aria-expanded','true');select.setAttribute('aria-controls',id)
  observer=new MutationObserver(read);observer.observe(select,{subtree:true,childList:true,attributes:true,characterData:true})
  await nextTick()
  const option=list.value?.querySelector<HTMLButtonElement>('[aria-selected=true]:not(:disabled)')||list.value?.querySelector<HTMLButtonElement>('[role=option]:not(:disabled)')
  option?.focus({preventScroll:true});option?.scrollIntoView({block:'nearest'})
}
function eligible(target:EventTarget|null){
  return target instanceof HTMLSelectElement&&!target.multiple&&target.size<=1&&!target.disabled&&target.closest('.desk[data-client-platform=android]')&&!target.closest('[inert]')?target:null
}
function pointer(event:Event){const select=eligible(event.target);if(!select)return;event.preventDefault();event.stopPropagation();if(event.type==='click')void show(select)}
function keyboard(event:KeyboardEvent){const select=eligible(event.target);if(!select||!['Enter',' ','ArrowDown','ArrowUp'].includes(event.key))return;event.preventDefault();event.stopPropagation();void show(select)}
function choose(item:Choice){
  const select=source.value,option=select?.options[item.index]
  if(!select?.isConnected||select.disabled||!option||option.value!==item.value||item.disabled||option.disabled||(option.parentElement instanceof HTMLOptGroupElement&&option.parentElement.disabled))return
  if(select.selectedIndex!==item.index){select.selectedIndex=item.index;select.dispatchEvent(new Event('input',{bubbles:true}));select.dispatchEvent(new Event('change',{bubbles:true}))}
  close()
}
function move(event:KeyboardEvent){
  if(!['ArrowDown','ArrowUp','Home','End'].includes(event.key)||event.target instanceof HTMLInputElement)return
  const options=Array.from(list.value?.querySelectorAll<HTMLButtonElement>('[role=option]:not(:disabled)')||[])
  if(!options.length)return
  event.preventDefault()
  const at=options.indexOf(document.activeElement as HTMLButtonElement)
  const index=event.key==='Home'?0:event.key==='End'?options.length-1:(at+(event.key==='ArrowUp'?-1:1)+options.length)%options.length
  options[index]?.focus();options[index]?.scrollIntoView({block:'nearest'})
}
function outside(event:MouseEvent){if(event.target!==dialog.value)return;const r=dialog.value.getBoundingClientRect();if(event.clientX<r.left||event.clientX>r.right||event.clientY<r.top||event.clientY>r.bottom)close()}
onMounted(()=>{document.addEventListener('pointerdown',pointer,true);document.addEventListener('click',pointer,true);document.addEventListener('keydown',keyboard,true)})
onUnmounted(()=>{close(false);document.removeEventListener('pointerdown',pointer,true);document.removeEventListener('click',pointer,true);document.removeEventListener('keydown',keyboard,true)})
</script>

<template>
  <Teleport to="body"><dialog ref="dialog" class="android-select-menu" :aria-labelledby="id+'-title'" @cancel.prevent="close()" @click="outside" @keydown="move">
    <header><h2 :id="id+'-title'">{{ caption }}</h2><button type="button" class="android-select-close" :aria-label="t('取消')" @click="close()"><X :size="18"/></button></header>
    <label v-if="choices.length>12" class="android-select-search"><Search :size="16"/><input v-model="query" type="search" :aria-label="t('搜索选项')" :placeholder="t('搜索选项')"/></label>
    <div :id="id" ref="list" class="android-select-options" role="listbox" :aria-label="caption">
      <button v-for="item in filtered" :key="item.index" type="button" role="option" :aria-selected="selected===item.index" :disabled="item.disabled" @click="choose(item)"><span><small v-if="item.group">{{ item.group }}</small>{{ item.label }}</span><Check v-if="selected===item.index" :size="17"/></button>
      <p v-if="!filtered.length" role="status">{{ t('没有匹配的选项') }}</p>
    </div>
  </dialog></Teleport>
</template>
