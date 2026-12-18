import React,{useState,useEffect} from 'react';
import { useApp } from '../../state/AppContext';
import { getVisibleSkills } from '../../services/mock/libraryService';
import { Icon } from '../icons/Icon';
import { Button, CheckInput, IconButton, Muted, Spacer } from '../common/FormControls';
import { SkillDetailPane } from './SkillDetailPane';

export const LibraryPage: React.FC = () => {
  const {
    state: s,
    update,
    openModal,
    openDetail,
    install,
    exportSkills,
  } = useApp();

  const [limit,setLimit]=useState(100);
  useEffect(()=>setLimit(100),[s.q,s.group,s.filter,s.sort]);
  const vs = getVisibleSkills(s);
  const allChecked = vs.length > 0 && vs.every((v) => s.selected.includes(v.id));
  const indeterminate = s.selected.length > 0 && !allChecked;

  return (
    <>
      <section className="listpane">
        <div className="toolbar">
          <div className="search">
            <Icon name="search" />
            <input
              id="field-search"
              data-field="search"
              aria-label="Tìm kiếm Skill"
              placeholder="Tìm kiếm Skill..."
              value={s.q}
              onChange={(e) =>
                update((st) => {
                  st.q = e.target.value;
                  st.selected = [];
                })
              }
            />
          </div>
          <IconButton
            icon="filter"
            label="Bộ lọc"
            onClick={() => openModal('filter')}
            className={s.filter === 'all' ? '' : 'active'}
          />
          <Button
            label="Nhập"
            icon="plus"
            className="primary"
            onClick={() =>
              openModal('import', {
                source: '',
                group: s.group === 'Tất cả' ? 'Chưa phân nhóm' : s.group,
                stage: 'source',
              })
            }
          />
        </div>

        <div className="subbar">
          <CheckInput
            label="Chọn tất cả"
            checked={allChecked}
            indeterminate={indeterminate}
            disabled={!vs.length}
            onChange={() =>
              update((st) => {
                st.selected = allChecked ? [] : vs.map((v) => v.id);
              })
            }
          />
          <span className="strong ellipsis">
            {s.selected.length
              ? `Đã chọn ${s.selected.length}`
              : s.group === 'Tất cả'
                ? 'Tất cả Skill'
                : s.group}
          </span>
          <Spacer />
          {s.selected.length ? (
            <>
              <Button label="Cài đặt" onClick={() => install([...s.selected])} />
              <Button label="Xuất" onClick={() => exportSkills([...s.selected])} />
              <Button
                label="Khác"
                onClick={() => openModal('bulk', { ids: [...s.selected] })}
              />
              <IconButton
                icon="close"
                label="Bỏ chọn"
                className="ghost"
                onClick={() =>
                  update((st) => {
                    st.selected = [];
                  })
                }
              />
            </>
          ) : (
            <Muted>{vs.length} Skill</Muted>
          )}
        </div>

        <div className="scroll" data-scroll="library">
          {vs.length ? (
            vs.slice(0,limit).map((v) => {
              const isSelected = s.selected.includes(v.id);
              const isRowHighlighted = isSelected || s.detail === v.id;
              return (
                <div
                  key={v.id}
                  className={`skillrow ${isRowHighlighted ? 'selected' : ''}`.trim()}
                >
                  <CheckInput
                    label={`Chọn ${v.n}`}
                    checked={isSelected}
                    onChange={() =>
                      update((st) => {
                        st.selected = st.selected.includes(v.id)
                          ? st.selected.filter((i) => i !== v.id)
                          : [...st.selected, v.id];
                      })
                    }
                  />
                  <button
                    type="button"
                    className="info"
                    data-focus={`Chi tiết ${v.n}`}
                    aria-label={`Chi tiết ${v.n}`}
                    onClick={() => openDetail(v.id)}
                  >
                    <Icon name="file" />
                    <span className="txt">
                      <span className="ellipsis strong" title={v.n}>
                        {v.n}
                      </span>
                      <span className="ellipsis muted" title={v.d}>
                        {v.d}
                      </span>
                    </span>
                  </button>
                  {v.status !== 'ok' ? (
                    <span
                      className="issue"
                      title={v.status === 'update' ? 'Cần cập nhật' : 'Xung đột'}
                    >
                      <Icon name={v.status === 'update' ? 'refresh' : 'warning'} />
                    </span>
                  ) : null}
                  <Button
                    label={v.a.length ? `${v.a.length} Agent` : 'Cài đặt'}
                    className="status"
                    ariaLabel={`Cài đặt ${v.n}`}
                    onClick={() => install([v.id], v.a.length ? 'manage' : 'install')}
                  />
                  <IconButton
                    icon="more"
                    label={`Thao tác ${v.n}`}
                    className="ghost"
                    onClick={() => openModal('skillMenu', { ids: [v.id] })}
                  />
                </div>
              );
            })
          ) : (
            <div className="empty">
              <Icon name="search" />
              <strong>
                {s.q || s.filter !== 'all'
                  ? 'Không tìm thấy Skill'
                  : 'Chưa có Skill trong nhóm'}
              </strong>
              <Muted>
                {s.q || s.filter !== 'all'
                  ? 'Thử từ khóa khác hoặc xóa bộ lọc.'
                  : 'Nhập Skill để bắt đầu quản lý.'}
              </Muted>
              <Button
                label={s.q || s.filter !== 'all' ? 'Xóa bộ lọc' : 'Nhập Skill'}
                onClick={() => {
                  if (s.q || s.filter !== 'all') {
                    update((st) => {
                      st.q = '';
                      st.filter = 'all';
                    });
                  } else {
                    openModal('import', {
                      stage: 'source',
                      group: s.group === 'Tất cả' ? 'Chưa phân nhóm' : s.group,
                    });
                  }
                }}
              />
            </div>
          )}
          {vs.length>limit?<Button label={`Hiện thêm (${limit}/${vs.length})`} onClick={()=>setLimit(n=>n+100)}/>:null}
        </div>
      </section>

      {s.detail ? <SkillDetailPane /> : null}
    </>
  );
};
