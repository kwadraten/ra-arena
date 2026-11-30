"""Recovery and early repair through legal seat-local action offers."""
import copy
import importlib.util
import tempfile
from pathlib import Path

spec = importlib.util.spec_from_file_location('checks', Path(__file__).with_name('check-iron-cheese.py'))
checks = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checks)
e = checks.entity


def main():
    with tempfile.TemporaryDirectory(prefix='iron-survival-') as tmp:
        for yard, factory, mcv, soldier in (
            ('GACNST', 'GAWEAP', 'AMCV', 'E1'),
            ('NACNST', 'NAWEAP', 'SMCV', 'E2'),
            ('YACNST', 'YAWEAP', 'PCV', 'INIT'),
        ):
            for offset in (0, 173):
                base = dict(frame=1000, rally=[100+offset, 100], maxOrdersPerStep=8,
                            buildings=[e('hq', yard, 50+offset, 50, 'building')], units=[], enemies=[],
                            economy=dict(credits=12000, powerOutput=500, powerDrain=0), actions=[], expect=[])
                lost = dict(frame=1400,
                            buildings=[e('factory', factory, 52+offset, 50, 'building')],
                            actions=[dict(id='rebuild',kind='produce',type=mcv,category='vehicle')], expect=['rebuild'])
                checks.run('iron', f'rebuild-{mcv}-{offset}', [base, lost], Path(tmp))
                captured = copy.deepcopy(lost)
                captured.update(buildings=[e('captured','NAHAND',52+offset,50,'building')],
                                actions=[dict(id='fight',kind='produce',type='E2',category='infantry')], expect=['fight'])
                checks.run('iron', f'captured-production-{mcv}-{offset}', [base,captured], Path(tmp))
                damaged = copy.deepcopy(base)
                damaged['buildings'][0]['health'] = 90
                damaged.update(actions=[dict(id='repair',kind='repair',unit='hq')],expect=['repair'])
                checks.run('iron', f'early-repair-{mcv}-{offset}', [damaged], Path(tmp))
                raided = copy.deepcopy(base)
                barracks = {'GACNST':'GAPILE','NACNST':'NAHAND','YACNST':'YABRCK'}[yard]
                raided['buildings'].append(e('barracks',barracks,54+offset,50,'building'))
                raided.update(enemies=[e('intruder','SENGINEER',67+offset,50,'infantry')],
                              actions=[dict(id='guard',kind='produce',type=soldier,category='infantry')],
                              expect=['guard'])
                checks.run('iron', f'early-picket-{mcv}-{offset}', [raided], Path(tmp))
                power={'GACNST':'GAPOWR','NACNST':'NAPOWR','YACNST':'YAPOWR'}[yard]
                outage=copy.deepcopy(base)
                outage['buildings'].append(e('plant',power,47+offset,50,'building'))
                outage.update(economy=dict(credits=850,powerOutput=100,powerDrain=200),
                              actions=[dict(id='power',kind='produce',type=power,category='building')],expect=['power'])
                checks.run('iron',f'restore-power-{mcv}-{offset}',[outage],Path(tmp))
                remote=copy.deepcopy(base)
                remote.update(frame=1400,buildings=raided['buildings']+[e('captured',yard,120+offset,90,'building')],
                              enemies=raided['enemies'],actions=[
                                  dict(id='home',kind='place',type=power,category='building',x=47+offset,y=50),
                                  dict(id='distant',kind='place',type=power,category='building',x=118+offset,y=90)],expect=['home'])
                checks.run('iron',f'keep-home-yard-{mcv}-{offset}',[base,remote],Path(tmp))
                tank,lab,depot,radar,refinery = {
                    'GACNST': ('MTNK','GATECH','GADEPT','GAAIRC','GAREFN'),
                    'NACNST': ('HTNK','NATECH','NADEPT','NARADR','NAREFN'),
                    'YACNST': ('LTNK','YATECH','YADEPT','NAPSIS','YAREFN'),
                }[yard]
                def building(id, type, x=50, y=50):
                    return e(id,type,x+offset,y,'building')
                def sell(id):
                    return dict(id='sell-'+id,kind='sell',unit=id)
                triage=copy.deepcopy(base)
                triage.update(buildings=[building('hq',yard),building('factory',factory,54),
                    building('plant',power,47),building('lab',lab,56),building('depot',depot,58)],
                    economy=dict(credits=1500,powerOutput=100,powerDrain=190),
                    enemies=[e('siege','HTNK',59+offset,53)],
                    production=[dict(type=power,category='building',state='building',progress=30,queued=0)],
                    actions=[sell(id) for id in ('hq','factory','plant','depot','lab')],expect=['sell-lab'])
                checks.run('iron',f'blackout-retention-{mcv}-{offset}',[triage],Path(tmp))
                # Healthy secondary production cannot be panic-sold under siege.
                safe=copy.deepcopy(triage)
                safe.update(economy=dict(credits=100,powerOutput=500,powerDrain=100),
                    buildings=triage['buildings'][:3]+[building('extra',factory,85)],
                    actions=[sell(id) for id in ('hq','factory','plant','extra')],expect=[])
                checks.run('iron',f'healthy-production-{mcv}-{offset}',[safe],Path(tmp))
                keep_tech=copy.deepcopy(triage)
                keep_tech.update(economy=dict(credits=100,powerOutput=500,powerDrain=100),
                    production=[],actions=[sell('lab'),sell('depot')],expect=[])
                checks.run('iron',f'no-tech-refund-loop-{mcv}-{offset}',[keep_tech],Path(tmp))
                husk=copy.deepcopy(keep_tech)
                husk['buildings'].append(building('husk',yard,100,80))
                husk.update(actions=[sell('hq'),sell('factory'),sell('husk')],expect=['sell-husk'])
                checks.run('iron',f'isolated-yard-husk-{mcv}-{offset}',[husk],Path(tmp))
                duplicate=copy.deepcopy(keep_tech)
                duplicate['buildings'].append(building('extra-yard',yard,58,53))
                duplicate.update(actions=[sell('hq'),sell('factory'),sell('extra-yard')],expect=['sell-extra-yard'])
                checks.run('iron',f'redundant-yard-funds-army-{mcv}-{offset}',[duplicate],Path(tmp))
                foothold=copy.deepcopy(duplicate)
                foothold['buildings'][-1]=building('extra-yard',yard,90,80)
                foothold.update(units=[e('screen',soldier,90+offset,82,'infantry')],expect=[])
                checks.run('iron',f'keep-only-beachhead-anchor-{mcv}-{offset}',[foothold],Path(tmp))
                anchored=copy.deepcopy(foothold)
                anchored['buildings'].append(building('forward-power',power,93,80))
                anchored['expect']=['sell-extra-yard']
                checks.run('iron',f'preserve-beachhead-without-extra-yard-{mcv}-{offset}',[anchored],Path(tmp))
                covered=copy.deepcopy(base)
                turret={'GACNST':'GAPILL','NACNST':'NALASR','YACNST':'YAGGUN'}[yard]
                covered.update(buildings=base['buildings']+[building('barracks',barracks,54),
                    building('guard1',turret,45,54),building('guard2',turret,55,54)],
                    enemies=[e('raider','E2',48+offset,55,'infantry')],
                    actions=[dict(id='more-concrete',kind='produce',type=turret,category='defense')],expect=[])
                checks.run('iron',f'yard-footprint-covered-{mcv}-{offset}',[covered],Path(tmp))
                engineer={'GACNST':'ENGINEER','NACNST':'SENGINEER','YACNST':'YENGINEER'}[yard]
                routing=copy.deepcopy(base)
                routing.update(frame=6000,rally=[70+offset,50],
                    buildings=[building('hq',yard),
                        dict(building('home-rax',barracks,52),capabilities=['primary_factory']),
                        dict(building('remote-rax',barracks,73),capabilities=['primary_factory'])],
                    enemies=[building('enemy','NACNST',80),building('other','YACNST',90,80)]
                        +[e('raider'+str(i),'E2',56+offset+i,53,'infantry') for i in range(4)],
                    terrain=[dict(x=x+offset,y=y,kind=0) for x in range(30,100) for y in range(30,90)],
                    actions=[dict(id='guard',kind='produce',type=soldier,category='infantry'),
                             dict(id='raid',kind='produce',type=engineer,category='infantry')],
                    expect=['r:0:primary_factory:home-rax','guard'])
                checks.run('iron',f'production-follows-unit-job-{mcv}-{offset}',[routing,
                    dict(frame=6400,expect=['guard']),
                    dict(frame=6800,production=[dict(type=engineer,category='infantry',state='building',progress=20,queued=0)],
                         expect=['r:2:primary_factory:remote-rax','guard']),
                    dict(frame=7200,production=[],expect=['r:3:primary_factory:home-rax','guard'])],Path(tmp))
                stand=copy.deepcopy(base)
                stand.update(frame=1400,buildings=[building('factory',factory,54),
                    building('barracks',barracks,52),building('plant',power,47)],
                    economy=dict(credits=34000,powerOutput=500,powerDrain=100),
                    production=[dict(type=lab,category='building',state='building',progress=5,queued=0)],
                    units=[e('fighter',soldier,53+offset,50,'infantry')],
                    enemies=[building('enemy','NACNST',80)],
                    actions=[dict(id='tank',kind='produce',type=tank,category='vehicle'),
                             dict(id='rifle',kind='produce',type=soldier,category='infantry'),
                             dict(id='cancel-lab',kind='cancel',type=lab,category='building'),
                             dict(id='hold-rifle',kind='hold',type=soldier,category='infantry'),
                             dict(id='advance',kind='attack_move',unit='fighter',x=70+offset,y=50)],
                    expect=['tank','rifle','cancel-lab','advance'])
                checks.run('iron',f'all-in-cash-{mcv}-{offset}',[base,stand],Path(tmp))
                poor=copy.deepcopy(stand)
                poor['economy']['credits']=500
                poor.update(actions=stand['actions'][1:3],expect=['rifle','cancel-lab'])
                checks.run('iron',f'zero-building-reserve-{mcv}-{offset}',[base,poor],Path(tmp))
                offered=copy.deepcopy(poor)
                offered['actions'].append(dict(id='mcv',kind='produce',type=mcv,category='vehicle'))
                checks.run('iron',f'unaffordable-mcv-keeps-fighting-{mcv}-{offset}',[base,offered],Path(tmp))
                offered['economy']['credits']=3500
                offered['expect']=['mcv','rifle','cancel-lab']
                checks.run('iron',f'affordable-mcv-first-{mcv}-{offset}',[base,offered],Path(tmp))
                busy_mcv=copy.deepcopy(offered)
                busy_mcv['production'].append(dict(type=tank,category='vehicle',state='building',progress=20,queued=1))
                busy_mcv['actions'].append(dict(id='tank',kind='produce',type=tank,category='vehicle'))
                checks.run('iron',f'mcv-behind-active-tank-{mcv}-{offset}',[base,busy_mcv],Path(tmp))
                paused=copy.deepcopy(poor)
                paused.update(production=[dict(type=soldier,category='infantry',state='paused',progress=10,queued=0)],
                    actions=[dict(id='resume',kind='resume',type=soldier,category='infantry')],expect=['resume'])
                checks.run('iron',f'all-in-resume-{mcv}-{offset}',[base,paused],Path(tmp))
                selloff=copy.deepcopy(stand)
                selloff.update(units=[],enemies=[],production=[],
                    buildings=stand['buildings']+[building('lab',lab,56),building('depot',depot,58),
                        building('duplicate',depot,59),building('refinery',refinery,60)],
                    economy=dict(credits=0,powerOutput=500,powerDrain=100),
                    actions=[sell(id) for id in ('factory','barracks','plant','lab','depot','duplicate','refinery')],
                    expect=['sell-depot'])
                # Remove the sold object, then re-rank the next observation.
                after=copy.deepcopy(selloff)
                after.update(frame=1800,buildings=[b for b in selloff['buildings'] if b['id']!='depot'],
                    actions=[a for a in selloff['actions'] if a['unit']!='depot'],expect=['sell-duplicate'])
                checks.run('iron',f'progressive-retention-{mcv}-{offset}',[base,selloff,after],Path(tmp))
                exhausted=copy.deepcopy(selloff)
                exhausted.update(buildings=stand['buildings'],actions=[sell('factory')],expect=[])
                checks.run('iron',f'last-idle-factory-{mcv}-{offset}',[base,exhausted,
                    dict(frame=1800,expect=['sell-factory'])],Path(tmp))
                terminal=copy.deepcopy(exhausted)
                terminal['actions']=[sell('factory'),sell('barracks'),sell('plant')]+stand['actions'][:2]
                terminal['expect']=['sell-factory']
                final_funds=dict(frame=1800,buildings=[b for b in terminal['buildings'] if b['id']!='factory'],
                    economy=dict(credits=1000,powerOutput=500,powerDrain=100),
                    actions=[sell('barracks'),sell('plant'),stand['actions'][1]],expect=['rifle'])
                checks.run('iron',f'fund-final-infantry-wave-{mcv}-{offset}',[base,terminal,final_funds,
                    dict(frame=2200,economy=dict(credits=0,powerOutput=500,powerDrain=100),expect=['sell-plant'])],Path(tmp))
                lanes=copy.deepcopy(stand)
                lanes['buildings'] += [building('airfield','GAAIRC',56),building('dock','NAYARD',60)]
                lanes['actions'] += [dict(id='air',kind='produce',type='ORCA',category='aircraft'),
                                    dict(id='ship',kind='produce',type='DRED',category='naval')]
                lanes['expect'] += ['air','ship']
                checks.run('iron',f'all-surviving-lanes-{mcv}-{offset}',[base,lanes],Path(tmp))
                besieged=copy.deepcopy(stand)
                besieged['buildings'].append(building('hq',yard))
                besieged['enemies']=[e('attacker'+str(i),'HTNK',56+offset+i%3,51+i//3) for i in range(20)]
                besieged['actions'][-1].update(x=55+offset,y=51)
                checks.run('iron',f'overwhelming-no-income-{mcv}-{offset}',[base,besieged],Path(tmp))
        foreign = copy.deepcopy(base)
        foreign['buildings'][0]['type'] = 'NACNST'
        recovery = dict(frame=1400,buildings=[e('captured','GAWEAP',52,50,'building')],
                        actions=[dict(id='foreign-mcv',kind='produce',type='AMCV',category='vehicle')],
                        expect=['foreign-mcv'])
        delivered = dict(frame=1800,units=[e('replacement','AMCV',55,50)],
                         actions=[dict(id='deploy',kind='deploy',unit='replacement')],expect=['deploy'])
        checks.run('iron','foreign-replacement-deploy',[foreign,recovery,delivered],Path(tmp))
        spec = importlib.util.spec_from_file_location('budget', Path(__file__).with_name('check-iron-budget.py'))
        budget = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(budget)
        spec = importlib.util.spec_from_file_location('ffa', Path(__file__).with_name('check-iron-ffa.py'))
        ffa = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(ffa)
        for faction in ('allied','soviet','yuri'):
            crowded=budget.scenario(faction,350,False,False,True)
            for step in crowded['steps'][1:]:
                step['buildings']=[b for b in step['buildings'] if not b['type'].endswith('CNST')]
                step['economy']['credits']=34000
            ffa.check('crowded-last-stand-'+faction,crowded,Path(tmp),budget=True)
    print('160 survival cases PASS')


if __name__ == '__main__':
    main()
