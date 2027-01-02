"""Generates the F1Manager24 UE 5.1 project the track cook runs in.

    gen_project.py <out dir> --game-config <dir> [--script-objects <json>] [--usmap <file>] [--classes A,B,...]

The project is named F1Manager24 so cooked paths are `F1Manager24/Content/...`, the same as the game's. Its renderer,
shader-format and texture settings are copied from the game's own config (`--game-config`: the folder holding the
game's DefaultEngine.ini and Windows/WindowsEngine.ini, read from the player's or our copy of the game, never
committed), so materials compile for exactly the shader platforms and permutations the game runs. Packaging is set
for an uncompressed IoStore cook with chunks, inline material shaders (bShareMaterialShaderCode=False) and nothing
of the engine's or the game's in the chunk we ship.

With `--usmap` (UE4SS's mappings dump of the game) and `--script-objects` (the game's /Script object paths, from
its global container), `--classes` names game classes to stub: C++ classes in modules named like the game's (RaceSim,
RaceGame, ...) so their /Script paths match, with the serialized properties of each and of every game struct and enum
they use. Cooking is versioned (tagged properties), so a stub needs the names and types of the properties a level
sets, not the game's memory layout. Without them the project has no C++ and cooks engine classes only, which is all
a scenery level needs.
"""

import argparse
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

PROJECT = 'F1Manager24'
ENGINE_ASSOCIATION = '5.1'
GAME_MODULES = ['Audio', 'GameDatabase', 'GUI', 'Rendering', 'RaceGame', 'GameLogic', 'RaceGameCore',
                'RaceManagement', 'RaceSim', 'StringVerification']
ENGINE_SECTIONS = ['/Script/HardwareTargeting.HardwareTargetingSettings', '/Script/Engine.RendererSettings',
                   '/Script/WindowsTargetPlatform.WindowsTargetSettings', '/Script/Engine.VirtualTexturePoolConfig',
                   'ConsoleVariables', 'DevOptions.Shaders']
PLUGINS = [('PythonScriptPlugin', True), ('EditorScriptingUtilities', True), ('SequencerScripting', True),
           ('Interchange', True), ('InterchangeEditor', True)]

ENGINE_STRUCTS = {
    'Vector': 'FVector', 'Vector2D': 'FVector2D', 'Vector4': 'FVector4', 'Rotator': 'FRotator', 'Quat': 'FQuat',
    'Transform': 'FTransform', 'LinearColor': 'FLinearColor', 'Color': 'FColor', 'Guid': 'FGuid', 'Box': 'FBox',
    'Box2D': 'FBox2D', 'IntPoint': 'FIntPoint', 'IntVector': 'FIntVector', 'SoftObjectPath': 'FSoftObjectPath',
    'SoftClassPath': 'FSoftClassPath', 'DateTime': 'FDateTime', 'Timespan': 'FTimespan',
    'InterpCurveVector': 'FInterpCurveVector', 'InterpCurveFloat': 'FInterpCurveFloat',
    'InterpCurveQuat': 'FInterpCurveQuat', 'SplineCurves': 'FSplineCurves', 'FloatRange': 'FFloatRange',
    'RuntimeFloatCurve': 'FRuntimeFloatCurve', 'GameplayTag': 'FGameplayTag',
    'GameplayTagContainer': 'FGameplayTagContainer', 'PrimaryAssetId': 'FPrimaryAssetId',
    'FrameNumber': 'FFrameNumber', 'FrameRate': 'FFrameRate', 'DirectoryPath': 'FDirectoryPath',
    'FilePath': 'FFilePath',
}
STRUCT_MODULES = {'GameplayTag': 'GameplayTags', 'GameplayTagContainer': 'GameplayTags', 'SplineCurves': 'Engine',
                  'FrameNumber': 'Core', 'FrameRate': 'Core'}
ENGINE_CLASSES = {
    'Object': ('UObject', 'UObject/Object.h', 'CoreUObject'),
    'Actor': ('AActor', 'GameFramework/Actor.h', 'Engine'),
    'Info': ('AInfo', 'GameFramework/Info.h', 'Engine'),
    'Pawn': ('APawn', 'GameFramework/Pawn.h', 'Engine'),
    'Character': ('ACharacter', 'GameFramework/Character.h', 'Engine'),
    'Controller': ('AController', 'GameFramework/Controller.h', 'Engine'),
    'PlayerController': ('APlayerController', 'GameFramework/PlayerController.h', 'Engine'),
    'GameModeBase': ('AGameModeBase', 'GameFramework/GameModeBase.h', 'Engine'),
    'GameMode': ('AGameMode', 'GameFramework/GameMode.h', 'Engine'),
    'GameStateBase': ('AGameStateBase', 'GameFramework/GameStateBase.h', 'Engine'),
    'HUD': ('AHUD', 'GameFramework/HUD.h', 'Engine'),
    'WorldSettings': ('AWorldSettings', 'GameFramework/WorldSettings.h', 'Engine'),
    'LevelScriptActor': ('ALevelScriptActor', 'Engine/LevelScriptActor.h', 'Engine'),
    'StaticMeshActor': ('AStaticMeshActor', 'Engine/StaticMeshActor.h', 'Engine'),
    'CameraActor': ('ACameraActor', 'Camera/CameraActor.h', 'Engine'),
    'Volume': ('AVolume', 'GameFramework/Volume.h', 'Engine'),
    'ActorComponent': ('UActorComponent', 'Components/ActorComponent.h', 'Engine'),
    'SceneComponent': ('USceneComponent', 'Components/SceneComponent.h', 'Engine'),
    'PrimitiveComponent': ('UPrimitiveComponent', 'Components/PrimitiveComponent.h', 'Engine'),
    'MeshComponent': ('UMeshComponent', 'Components/MeshComponent.h', 'Engine'),
    'StaticMeshComponent': ('UStaticMeshComponent', 'Components/StaticMeshComponent.h', 'Engine'),
    'SplineComponent': ('USplineComponent', 'Components/SplineComponent.h', 'Engine'),
    'CameraComponent': ('UCameraComponent', 'Camera/CameraComponent.h', 'Engine'),
    'DataAsset': ('UDataAsset', 'Engine/DataAsset.h', 'Engine'),
    'PrimaryDataAsset': ('UPrimaryDataAsset', 'Engine/DataAsset.h', 'Engine'),
    'GameInstance': ('UGameInstance', 'Engine/GameInstance.h', 'Engine'),
    'GameInstanceSubsystem': ('UGameInstanceSubsystem', 'Subsystems/GameInstanceSubsystem.h', 'Engine'),
    'WorldSubsystem': ('UWorldSubsystem', 'Subsystems/WorldSubsystem.h', 'Engine'),
    'DeveloperSettings': ('UDeveloperSettings', 'Engine/DeveloperSettings.h', 'DeveloperSettings'),
    'UserWidget': ('UUserWidget', 'Blueprint/UserWidget.h', 'UMG'),
    'LevelSequenceActor': ('ALevelSequenceActor', 'LevelSequenceActor.h', 'LevelSequence'),
    'BlueprintFunctionLibrary': ('UBlueprintFunctionLibrary', 'Kismet/BlueprintFunctionLibrary.h', 'Engine'),
}
SCALARS = {'Bool': 'bool', 'Int': 'int32', 'Float': 'float', 'Double': 'double', 'Name': 'FName', 'Str': 'FString',
           'Text': 'FText', 'UInt64': 'uint64', 'UInt32': 'uint32', 'UInt16': 'uint16', 'Int64': 'int64',
           'Int16': 'int16', 'Int8': 'int8', 'Byte': 'uint8'}


def read_ini(path):
    sections = {}
    order = []
    current = None
    with open(path, 'rb') as f:
        raw = f.read()
    encoding = 'utf-16' if raw.startswith((b'\xff\xfe', b'\xfe\xff')) else 'utf-8-sig'
    for line in raw.decode(encoding).splitlines():
        s = line.strip()
        if s.startswith('[') and s.endswith(']'):
            current = s[1:-1]
            if current not in sections:
                sections[current] = []
                order.append(current)
        elif current is not None and s and not s.startswith(';'):
            sections[current].append(s)
    return order, sections


def write_ini(path, sections):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    out = []
    for name, lines in sections:
        out.append(f'[{name}]')
        out.extend(lines)
        out.append('')
    with open(path, 'w', encoding='utf-8', newline='\r\n') as f:
        f.write('\n'.join(out))


def engine_ini(game_config):
    order, game = read_ini(os.path.join(game_config, 'DefaultEngine.ini'))
    missing = [s for s in ENGINE_SECTIONS[:3] if s not in game]
    if missing:
        raise SystemExit(f'{game_config}/DefaultEngine.ini lacks {missing}: is it the game\'s?')
    sections = [(s, list(game[s])) for s in ENGINE_SECTIONS if s in game]
    cvars = next((lines for name, lines in sections if name == 'ConsoleVariables'), None)
    if cvars is None:
        cvars = []
        sections.append(('ConsoleVariables', cvars))
    cvars.append('Interchange.FeatureFlags.Import.GLTF=True')
    sections += [
        ('/Script/EngineSettings.GameMapsSettings', ['GameDefaultMap=', 'EditorStartupMap=']),
        ('/Script/UnrealEd.CookerSettings', ['bEnableBuildDDCInBackground=False']),
        ('/Script/PythonScriptPlugin.PythonScriptPluginSettings', ['bDeveloperMode=False',
                                                                    'bRemoteExecution=False']),
    ]
    return sections


def game_ini():
    return [
        ('/Script/EngineSettings.GeneralProjectSettings', [f'ProjectName={PROJECT}',
                                                           'Description=Swofty Launcher track cook (not the game)']),
        ('/Script/UnrealEd.ProjectPackagingSettings', [
            'Build=IfProjectHasCode', 'BuildConfiguration=PPBC_Shipping', 'UsePakFile=True', 'bUseIoStore=True',
            'bUseZenStore=False', 'bMakeBinaryConfig=False', 'bGenerateChunks=True', 'bGenerateNoChunks=False',
            'bChunkHardReferencesOnly=False', 'bForceOneChunkPerFile=False', 'bCompressed=False',
            'bShareMaterialShaderCode=False', 'bSharedMaterialNativeLibraries=False',
            'bDeterministicShaderCodeOrder=False', 'bSkipEditorContent=True', 'bSkipMovies=True', 'bCookAll=False',
            'bCookMapsOnly=False', 'IncludePrerequisites=False', 'IncludeCrashReporter=False',
            'IncludeDebugFiles=False', 'ForDistribution=False', 'InternationalizationPreset=English',
            '-CulturesToStage=en', '+CulturesToStage=en', '+DirectoriesToNeverCook=(Path="/Interchange/Pipelines")',
        ]),
        ('/Script/Engine.AssetManagerSettings', [
            '!PrimaryAssetTypesToScan=ClearArray',
            '+PrimaryAssetTypesToScan=(PrimaryAssetType="PrimaryAssetLabel",AssetBaseClass="/Script/Engine.Primary'
            'AssetLabel",bHasBlueprintClasses=False,bIsEditorOnly=True,Directories=((Path="/Game/SwoftyTracks")),'
            'SpecificAssets=,Rules=(Priority=-1,ChunkId=-1,bApplyRecursively=True,CookRule=Unknown))',
            'bOnlyCookProductionAssets=False',
            'bShouldManagerDetermineTypeAndName=False',
        ]),
    ]


def ident(name):
    return re.sub(r'[^A-Za-z0-9_]', '_', name)


class Stubs:
    def __init__(self, usmap, script_objects, wanted):
        self.u = usmap
        self.module_of = {}
        for path in script_objects:
            if path.startswith('/Script/') and '.' in path and ':' not in path:
                module, name = path[len('/Script/'):].split('.', 1)
                self.module_of.setdefault(name, module)
        self.classes = {}
        self.structs = {}
        self.enums = {}
        self.warnings = []
        for w in wanted:
            self.add_class(w)

    def game(self, name):
        return self.module_of.get(name) in GAME_MODULES

    def engine_class(self, name):
        while name and name not in ENGINE_CLASSES:
            info = self.u.structs.get(name)
            name = info['super'] if info else None
        return ENGINE_CLASSES[name or 'Object']

    def add_class(self, name):
        if name in self.classes:
            return
        info = self.u.structs.get(name)
        if info is None or not self.game(name):
            self.warnings.append(f'{name}: not a game class in the usmap and script objects; skipped')
            return
        self.classes[name] = None
        sup = info['super']
        if sup and self.game(sup):
            self.add_class(sup)
        props = [p for p in (self.prop(p, name) for p in info['props']) if p]
        self.classes[name] = dict(module=self.module_of[name], super=sup, props=props)

    def add_struct(self, name):
        if name in self.structs:
            return True
        info = self.u.structs.get(name)
        if info is None or not self.game(name):
            return False
        self.structs[name] = None
        sup = info['super']
        if not (sup and self.game(sup)):
            sup = None
        elif not self.add_struct(sup):
            self.warnings.append(f'{name}: superclass {sup} is not a game struct in the usmap; left out')
            sup = None
        props = [p for p in (self.prop(p, name) for p in info['props']) if p]
        self.structs[name] = dict(module=self.module_of[name], super=sup, props=props)
        return True

    def add_enum(self, name):
        if name in self.enums or name not in self.u.enums:
            return name in self.enums or name in self.u.enums
        self.enums[name] = dict(module=self.module_of.get(name, 'RaceSim'), values=self.u.enums[name])
        return True

    def cpp(self, t, owner):
        kind = t[0]
        if kind in SCALARS:
            return SCALARS[kind]
        if kind == 'Enum':
            inner, enum = t[1], t[2]
            if self.game(enum) and self.add_enum(enum):
                return enum
            return SCALARS.get(inner[0], 'uint8')
        if kind == 'Struct':
            name = t[1]
            if name in ENGINE_STRUCTS:
                return ENGINE_STRUCTS[name]
            if self.add_struct(name):
                return 'F' + name
            return None
        if kind == 'Object':
            return 'TObjectPtr<UObject>'
        if kind in ('SoftObject', 'AssetObject'):
            return 'TSoftObjectPtr<UObject>'
        if kind == 'WeakObject':
            return 'TWeakObjectPtr<UObject>'
        if kind == 'LazyObject':
            return 'TLazyObjectPtr<UObject>'
        if kind in ('Array', 'Set'):
            inner = self.cpp(t[1], owner)
            if not inner or inner == 'bool' and kind == 'Set':
                return None
            return f'{"TArray" if kind == "Array" else "TSet"}<{inner}>'
        if kind == 'Map':
            k, v = self.cpp(t[1], owner), self.cpp(t[2], owner)
            return f'TMap<{k}, {v}>' if k and v else None
        return None

    def prop(self, p, owner):
        t = self.cpp(p['type'], owner)
        if t is None:
            self.warnings.append(f'{owner}.{p["name"]}: {p["type"]} has no stub type; left out')
            return None
        return dict(name=ident(p['name']), type=t, dim=p['dim'])

    def prefix(self, name):
        n = name
        while n:
            if n == 'Actor':
                return 'A'
            info = self.u.structs.get(n)
            n = info['super'] if info else None
        return 'U'

    def write(self, out):
        by_module = {}
        for kind, table in (('enum', self.enums), ('struct', self.structs), ('class', self.classes)):
            for name, info in table.items():
                if info:
                    by_module.setdefault(info['module'], []).append((kind, name, info))
        modules = sorted(by_module)
        for m in modules:
            deps = set()
            includes = set()
            body = []
            for kind, name, info in self.ordered(by_module[m]):
                if kind == 'enum':
                    values = [ident(v.split('::')[-1]) for v in info['values']]
                    values = [v for v in values if not v.endswith('_MAX')]
                    body.append('UENUM()')
                    body.append(f'enum class {name} : {"uint8" if len(values) < 255 else "int32"}')
                    body.append('{')
                    for v in values:
                        body.append(f'\t{"_" + v if v[:1].isdigit() else v},')
                    body.append('};')
                    body.append('')
                    continue
                if kind == 'struct':
                    sup = f' : public F{info["super"]}' if info['super'] else ''
                    if info['super'] and info['super'] in self.structs and self.structs[info['super']]:
                        other = self.structs[info['super']]['module']
                        if other != m:
                            deps.add(other)
                            includes.add(f'{other}Stubs.h')
                    body.append('USTRUCT(BlueprintType)')
                    body.append(f'struct F{name}{sup}')
                    body.append('{')
                    body.append('\tGENERATED_BODY()')
                else:
                    sup = info['super']
                    if sup and sup in self.classes:
                        parent = self.prefix(sup) + sup
                        other = self.classes[sup]['module']
                        if other != m:
                            deps.add(other)
                            includes.add(f'{other}Stubs.h')
                    else:
                        parent, header, module = self.engine_class(sup)
                        includes.add(header)
                        deps.add(module)
                    body.append('UCLASS(BlueprintType, Blueprintable)')
                    body.append(f'class {m.upper()}_API {self.prefix(name)}{name} : public {parent}')
                    body.append('{')
                    body.append('\tGENERATED_BODY()')
                    body.append('public:')
                for p in info['props']:
                    dim = f'[{p["dim"]}]' if p['dim'] > 1 else ''
                    body.append('\tUPROPERTY(EditAnywhere, BlueprintReadWrite)')
                    body.append(f'\t{p["type"]} {p["name"]}{dim};')
                body.append('};')
                body.append('')
            for t in self.struct_modules(by_module[m]):
                if t != m:
                    deps.add(t)
                    includes.add(f'{t}Stubs.h')
            src = os.path.join(out, 'Source', m)
            os.makedirs(os.path.join(src, 'Public'), exist_ok=True)
            os.makedirs(os.path.join(src, 'Private'), exist_ok=True)
            head = ['#pragma once', '', '#include "CoreMinimal.h"', '#include "Engine/DataTable.h"',
                    '#include "Components/SplineComponent.h"']
            head += [f'#include "{i}"' for i in sorted(includes)]
            head += [f'#include "{m}Stubs.generated.h"', '']
            open(os.path.join(src, 'Public', f'{m}Stubs.h'), 'w').write('\n'.join(head + body))
            primary = m == modules[0]
            impl = (f'IMPLEMENT_PRIMARY_GAME_MODULE(FDefaultGameModuleImpl, {m}, "{PROJECT}");' if primary
                    else f'IMPLEMENT_MODULE(FDefaultModuleImpl, {m});')
            open(os.path.join(src, 'Private', f'{m}Module.cpp'), 'w').write(
                f'#include "{m}Stubs.h"\n#include "Modules/ModuleManager.h"\n\n{impl}\n')
            dep_list = ', '.join(f'"{d}"' for d in sorted({'Core', 'CoreUObject', 'Engine'} | deps))
            open(os.path.join(src, f'{m}.Build.cs'), 'w').write(
                'using UnrealBuildTool;\n\n'
                f'public class {m} : ModuleRules\n{{\n\tpublic {m}(ReadOnlyTargetRules Target) : base(Target)\n\t{{\n'
                '\t\tPCHUsage = PCHUsageMode.UseExplicitOrSharedPCHs;\n'
                f'\t\tPublicDependencyModuleNames.AddRange(new string[] {{ {dep_list} }});\n\t}}\n}}\n')
        return modules

    def struct_modules(self, items):
        out = set()
        for _, _, info in items:
            for p in info.get('props', []):
                for name in re.findall(r'\bF([A-Za-z0-9_]+)\b', p['type']):
                    if name in self.structs and self.structs[name]:
                        out.add(self.structs[name]['module'])
                for name in re.findall(r'\b(E[A-Za-z0-9_]+)\b', p['type']):
                    if name in self.enums:
                        out.add(self.enums[name]['module'])
        return out

    def ordered(self, items):
        done = set()
        out = []
        index = {(k, n): (k, n, i) for k, n, i in items}

        def visit(kind, name):
            if (kind, name) in done or (kind, name) not in index:
                return
            done.add((kind, name))
            info = index[(kind, name)][2]
            if kind in ('struct', 'class') and info.get('super'):
                visit(kind, info['super'])
            for p in info.get('props', []):
                for s in re.findall(r'\bF([A-Za-z0-9_]+)\b', p['type']):
                    visit('struct', s)
            out.append(index[(kind, name)])

        for k, n, _ in items:
            if k == 'enum':
                visit(k, n)
        for k, n, _ in items:
            visit(k, n)
        return out


def targets(out, modules):
    src = os.path.join(out, 'Source')
    os.makedirs(src, exist_ok=True)
    names = ', '.join(f'"{m}"' for m in modules)
    for name, kind in ((PROJECT, 'Game'), (PROJECT + 'Editor', 'Editor')):
        open(os.path.join(src, f'{name}.Target.cs'), 'w').write(
            'using UnrealBuildTool;\n\n'
            f'public class {name}Target : TargetRules\n{{\n\tpublic {name}Target(TargetInfo Target) : base(Target)\n'
            f'\t{{\n\t\tType = TargetType.{kind};\n\t\tDefaultBuildSettings = BuildSettingsVersion.V2;\n'
            '\t\tIncludeOrderVersion = EngineIncludeOrderVersion.Unreal5_1;\n'
            f'\t\tExtraModuleNames.AddRange(new string[] {{ {names} }});\n\t}}\n}}\n')


def uproject(out, modules):
    d = {
        'FileVersion': 3,
        'EngineAssociation': ENGINE_ASSOCIATION,
        'Category': '',
        'Description': 'Swofty Launcher track cook project for F1 Manager 2024 (UE 5.1.1)',
        'Plugins': [{'Name': n, 'Enabled': e, 'TargetAllowList': ['Editor']} for n, e in PLUGINS],
    }
    if modules:
        d['Modules'] = [{'Name': m, 'Type': 'Runtime', 'LoadingPhase': 'Default'} for m in modules]
    open(os.path.join(out, PROJECT + '.uproject'), 'w').write(json.dumps(d, indent='\t') + '\n')


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('out')
    ap.add_argument('--game-config', required=True)
    ap.add_argument('--script-objects')
    ap.add_argument('--usmap')
    ap.add_argument('--classes', default='')
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    os.makedirs(os.path.join(out, 'Content', 'SwoftyTracks'), exist_ok=True)
    write_ini(os.path.join(out, 'Config', 'DefaultEngine.ini'), engine_ini(a.game_config))
    write_ini(os.path.join(out, 'Config', 'DefaultGame.ini'), game_ini())
    win = os.path.join(a.game_config, 'Windows', 'WindowsEngine.ini')
    if os.path.exists(win):
        order, s = read_ini(win)
        write_ini(os.path.join(out, 'Config', 'Windows', 'WindowsEngine.ini'), [(n, s[n]) for n in order])
    modules = []
    wanted = [c for c in a.classes.split(',') if c]
    if wanted:
        if not (a.usmap and a.script_objects):
            raise SystemExit('--classes needs --usmap and --script-objects')
        from usmap import Usmap
        so = json.load(open(a.script_objects))
        paths = [v['path'] if isinstance(v, dict) else v for v in (so.values() if isinstance(so, dict) else so)]
        stubs = Stubs(Usmap(a.usmap), paths, wanted)
        modules = stubs.write(out)
        targets(out, modules)
        for w in stubs.warnings:
            print('warning:', w)
        print(f'stubs: {len(stubs.classes)} classes, {len(stubs.structs)} structs, {len(stubs.enums)} enums in '
              f'{", ".join(modules)}')
    uproject(out, modules)
    print(f'{out}/{PROJECT}.uproject written')


if __name__ == '__main__':
    main()
